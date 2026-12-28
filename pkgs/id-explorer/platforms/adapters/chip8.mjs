// CHIP-8 / Super-CHIP / XO-CHIP System Adapter (Contract #3, Epic #31813 M3-B1 #31684 & M3-B2 #31680).
//
// Thin Contract #3 wrapper around the SINGLE real `pkgs/id/apps/chip8/game/Game.roc`
// VM host bridge (`dispatch`, `records`, `snapshot`, `restore`, `view`).
//
// Zero opcode duplication: every instruction, timer tick, reset, eject, and
// snapshot executes inside the Roc VM. When no host bridge is supplied, all
// execution methods fail closed with `missing_vm_host` rather than faking results.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  formatSafeSystemIdLabel,
} from "../system-registry.mjs";

export const CHIP8_SYSTEM_ID = "chip8";
export const CHIP8_PROFILE_ID = "chip8";
export const SCHIP_PROFILE_ID = "superchip";
export const XOCHIP_PROFILE_ID = "xochip";
export const CHIP8_MAX_ROM_BYTES = 3584;
export const CHIP8_MEM_BYTES = 4096;
export const XOCHIP_MAX_ROM_BYTES = 65024;
export const XOCHIP_MEM_BYTES = 65536;
export const CHIP8_DEFAULT_TICKRATE = 10;
export const CHIP8_MAX_TICKRATE = 1000;
export const CHIP8_MAX_STEP_BURST = 10000;
export const CHIP8_MAX_TICK_BURST = 600;
export const CHIP8_SAVE_STATE_VERSION = 3;

export const CHIP8_SUPPORTED_PROFILES = Object.freeze([
  CHIP8_PROFILE_ID,
  SCHIP_PROFILE_ID,
  XOCHIP_PROFILE_ID,
]);

export const CHIP8_PROFILE_LIMITS = deepFreeze({
  chip8: {
    profileId: "chip8",
    displayName: "CHIP-8",
    compatibility: {
      upstreamName: "CHIP-8",
      tier: "cartridge-runtime",
      guestFormat: "CHIP-8 bytecode ROM (.ch8)",
      scope:
        "Pure Roc CHIP-8 bytecode VM (64x32 1bpp, 4 KiB RAM, 3584 B ROM cap). Runs CHIP-8 bytecode only; not an ID/Roc app platform.",
    },
    maxRomBytes: CHIP8_MAX_ROM_BYTES,
    maxMemoryBytes: CHIP8_MEM_BYTES,
    width: 64,
    height: 32,
    planes: 1,
    audioPatternBytes: 0,
    displayFormat: "1bpp-mono",
    audio: "beep",
    defaultTickrate: 10,
  },
  superchip: {
    profileId: "superchip",
    displayName: "Super-CHIP",
    compatibility: {
      upstreamName: "Super-CHIP",
      tier: "cartridge-runtime",
      guestFormat: "Super-CHIP bytecode ROM (.ch8)",
      scope:
        "Pure Roc Super-CHIP bytecode VM (128x64 hi-res 1bpp, 4 KiB RAM, 3584 B ROM cap). Runs Super-CHIP bytecode only; not an ID/Roc app platform.",
    },
    maxRomBytes: CHIP8_MAX_ROM_BYTES,
    maxMemoryBytes: CHIP8_MEM_BYTES,
    width: 128,
    height: 64,
    planes: 1,
    audioPatternBytes: 0,
    displayFormat: "1bpp-mono",
    audio: "beep",
    defaultTickrate: 20,
  },
  xochip: {
    profileId: "xochip",
    displayName: "XO-CHIP",
    compatibility: {
      upstreamName: "XO-CHIP",
      tier: "cartridge-runtime",
      guestFormat: "XO-CHIP bytecode ROM (.ch8)",
      scope:
        "Pure Roc XO-CHIP bytecode VM (128x64 2-plane 4-color, 64 KiB RAM, 65024 B ROM cap, 16 B audio pattern). Runs XO-CHIP bytecode only; not an ID/Roc app platform.",
    },
    maxRomBytes: XOCHIP_MAX_ROM_BYTES,
    maxMemoryBytes: XOCHIP_MEM_BYTES,
    width: 128,
    height: 64,
    planes: 2,
    audioPatternBytes: 16,
    displayFormat: "2bpp-4color",
    audio: "pattern",
    defaultTickrate: 30,
  },
});

const SUPPORTED_PROFILE_SET = new Set(CHIP8_SUPPORTED_PROFILES);

const SNAPSHOT_REFUSAL_ERRORS = new Set([
  "unsupported_profile",
  "profile_mismatch",
  "invalid_rom_hex",
  "rom_too_large",
  "invalid_snapshot",
  "unsupported_snapshot_version",
]);

function getProfileSpec(profileId) {
  return typeof profileId === "string" ? CHIP8_PROFILE_LIMITS[profileId] ?? null : null;
}

export function buildChip8Descriptor(profileId = CHIP8_PROFILE_ID, overrides = {}) {
  const spec = getProfileSpec(profileId) ?? CHIP8_PROFILE_LIMITS.chip8;
  return deepFreeze({
    systemId: CHIP8_SYSTEM_ID,
    profileId: spec.profileId,
    displayName: spec.displayName,
    runtimeId: "chip8-roc",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: { ...spec.compatibility },
    declarationPath: "pkgs/id/platforms/fantasy-console/chip8.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/chip8.mjs",
    status: "active",
    extensions: [".ch8"],
    limits: {
      maxRomBytes: spec.maxRomBytes,
      maxMemoryBytes: spec.maxMemoryBytes,
      maxFuelPerFrame: CHIP8_MAX_TICKRATE,
      targetHz: 60,
      width: overrides.width ?? spec.width,
      height: overrides.height ?? spec.height,
      planes: spec.planes,
      audioPatternBytes: spec.audioPatternBytes,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: spec.displayFormat,
      input: ["hex-keypad"],
      stepMode: "instruction",
      audio: spec.audio,
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "CC0-1.0",
      upstreamUrl: "https://github.com/JohnEarnest/chip8Archive",
      revision: "761e3ffc63f43e6a849e80714122feff2afca208",
      noticesPath: "pkgs/id-explorer/platforms/notices/chip8-archive.json",
    },
    cabinetRoute: "/try/system/chip8/",
  });
}

export const CHIP8_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: CHIP8_SYSTEM_ID,
  profileId: CHIP8_PROFILE_ID,
  displayName: "CHIP-8",
  runtimeId: "chip8-roc",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: { ...CHIP8_PROFILE_LIMITS.chip8.compatibility },
  declarationPath: "pkgs/id/platforms/fantasy-console/chip8.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/chip8.mjs",
  status: "active",
  extensions: [".ch8"],
  limits: {
    maxRomBytes: CHIP8_MAX_ROM_BYTES,
    maxMemoryBytes: CHIP8_MEM_BYTES,
    maxFuelPerFrame: CHIP8_MAX_TICKRATE,
    targetHz: 60,
    width: 64,
    height: 32,
    planes: 1,
    audioPatternBytes: 0,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "1bpp-mono",
    input: ["hex-keypad"],
    stepMode: "instruction",
    audio: "beep",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "CC0-1.0",
    upstreamUrl: "https://github.com/JohnEarnest/chip8Archive",
    revision: "761e3ffc63f43e6a849e80714122feff2afca208",
    noticesPath: "pkgs/id-explorer/platforms/notices/chip8-archive.json",
  },
  cabinetRoute: "/try/system/chip8/",
});

export function bytesToUpperHex(bytes) {
  let out = "";
  for (let i = 0; i < bytes.length; i += 1) {
    out += bytes[i].toString(16).padStart(2, "0");
  }
  return out.toUpperCase();
}

function clampInt(val, min, max, fallback) {
  if (typeof val !== "number" || !Number.isFinite(val)) return fallback;
  const n = Math.trunc(val);
  if (n < min) return min;
  if (n > max) return max;
  return n;
}

function clampTickrate(val) {
  if (typeof val !== "number" || !Number.isFinite(val)) return CHIP8_DEFAULT_TICKRATE;
  const n = Math.trunc(val);
  if (n <= 0) return CHIP8_DEFAULT_TICKRATE;
  if (n > CHIP8_MAX_TICKRATE) return CHIP8_MAX_TICKRATE;
  return n;
}

function decodeRomHex(text, maxRomBytes = CHIP8_MAX_ROM_BYTES) {
  if (typeof text !== "string") {
    return {
      ok: false,
      code: "invalid_rom_hex",
      reason: "Snapshot cart_rom must be a hex string",
    };
  }
  const cleaned = text.replace(/[ \t\n\r]+/g, "");
  if (cleaned.length === 0 || cleaned.length % 2 !== 0 || !/^[0-9a-fA-F]+$/.test(cleaned)) {
    return {
      ok: false,
      code: "invalid_rom_hex",
      reason: "Snapshot cart_rom is not valid even-length hex",
    };
  }
  const byteLen = cleaned.length / 2;
  if (byteLen > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `Snapshot cart_rom is ${byteLen} bytes; max size is ${maxRomBytes} bytes`,
    };
  }
  const bytes = new Uint8Array(byteLen);
  for (let i = 0; i < byteLen; i += 1) {
    bytes[i] = parseInt(cleaned.slice(i * 2, i * 2 + 2), 16);
  }
  return { ok: true, bytes };
}

function parseJsonObject(raw) {
  if (raw && typeof raw === "object" && !Array.isArray(raw)) return raw;
  if (typeof raw !== "string" || !raw.trim()) return null;
  try {
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function isStrictHexBytes(value, expectedBytes) {
  return (
    typeof value === "string" &&
    value.length === expectedBytes * 2 &&
    (value.length === 0 || /^[0-9a-fA-F]+$/.test(value))
  );
}

function validateV3SnapshotFields(snapDoc, snapProfile) {
  const hasOwn = (key) => Object.prototype.hasOwnProperty.call(snapDoc, key);
  let hires = false;
  if (hasOwn("hires")) {
    if (typeof snapDoc.hires !== "boolean") {
      return {
        ok: false,
        code: "invalid_snapshot",
        reason: "Snapshot v_ver 3 field 'hires' must be a boolean",
      };
    }
    hires = snapDoc.hires;
  }
  if (hasOwn("planes")) {
    if (
      typeof snapDoc.planes !== "number" ||
      !Number.isInteger(snapDoc.planes) ||
      snapDoc.planes < 0 ||
      snapDoc.planes > 3
    ) {
      return {
        ok: false,
        code: "invalid_snapshot",
        reason: "Snapshot v_ver 3 field 'planes' must be an integer 0..3",
      };
    }
  }
  if (hasOwn("pitch")) {
    if (
      typeof snapDoc.pitch !== "number" ||
      !Number.isInteger(snapDoc.pitch) ||
      snapDoc.pitch < 0 ||
      snapDoc.pitch > 255
    ) {
      return {
        ok: false,
        code: "invalid_snapshot",
        reason: "Snapshot v_ver 3 field 'pitch' must be an integer 0..255",
      };
    }
  }
  if (hasOwn("fb2")) {
    const expectedFb2Bytes = snapProfile === XOCHIP_PROFILE_ID ? (hires ? 1024 : 256) : 0;
    if (!isStrictHexBytes(snapDoc.fb2, expectedFb2Bytes)) {
      return {
        ok: false,
        code: "invalid_snapshot",
        reason:
          expectedFb2Bytes === 0
            ? `Snapshot v_ver 3 field 'fb2' must be empty for profile '${snapProfile}'`
            : `Snapshot v_ver 3 field 'fb2' must be ${expectedFb2Bytes} bytes of even-length hex`,
      };
    }
  }
  if (hasOwn("rpl") && !isStrictHexBytes(snapDoc.rpl, 16)) {
    return {
      ok: false,
      code: "invalid_snapshot",
      reason: "Snapshot v_ver 3 field 'rpl' must be 16 bytes of even-length hex",
    };
  }
  if (hasOwn("audio_pattern") && !isStrictHexBytes(snapDoc.audio_pattern, 16)) {
    return {
      ok: false,
      code: "invalid_snapshot",
      reason: "Snapshot v_ver 3 field 'audio_pattern' must be 16 bytes of even-length hex",
    };
  }
  return { ok: true };
}

function parseKeyCode(key) {
  if (typeof key === "number" && Number.isInteger(key) && key >= 0 && key <= 15) {
    return key;
  }
  if (typeof key === "string" && /^[0-9a-fA-F]$/.test(key.trim())) {
    return parseInt(key.trim(), 16);
  }
  return null;
}

/**
 * Create a Contract #3 CHIP-8 adapter bound to a real Game.roc VM host bridge.
 *
 * Host bridge contract:
 *   - dispatch(commandStr): sends one JSON/text event to Game.program.update
 *   - records(): returns JSON string or object from Game.program.records
 *   - snapshot(): returns JSON string from Game.program.snapshot
 *   - restore(snapshotJson): calls Game.program.restore
 *   - view?(): optional Screen JSON v1 string from Game.program.view
 *   - executionTier?: low-cardinality runtime label (e.g. "roc-wasm", "roc-stdio")
 */
export function createChip8Adapter({
  host = null,
  descriptor = CHIP8_SYSTEM_DESCRIPTOR,
  executionTier = null,
  profileId = null,
} = {}) {
  const baseDesc =
    descriptor === null || descriptor === undefined || descriptor === CHIP8_SYSTEM_DESCRIPTOR
      ? CHIP8_SYSTEM_DESCRIPTOR
      : assertDescriptorForSystem(descriptor, CHIP8_SUPPORTED_PROFILES, "CHIP-8");
  if (profileId !== null && !SUPPORTED_PROFILE_SET.has(profileId)) {
    throw new RangeError(
      `Unsupported CHIP-8 profile: '${formatSafeSystemIdLabel(profileId)}' (supported: ${CHIP8_SUPPORTED_PROFILES.join(", ")})`,
    );
  }
  const lockedProfile = profileId !== null ? profileId : null;
  const tier =
    typeof executionTier === "string" && executionTier.trim()
      ? executionTier.trim().slice(0, 32)
      : host && typeof host.executionTier === "string" && host.executionTier.trim()
        ? host.executionTier.trim().slice(0, 32)
        : "roc-unattached";

  let activeProfileId = lockedProfile ?? (SUPPORTED_PROFILE_SET.has(baseDesc.profileId) ? baseDesc.profileId : CHIP8_PROFILE_ID);
  let loaded = false;
  let paused = true;
  let cartId = "";
  let cartDigest = "";
  let pinnedRom = null;
  let frameCount = 0;
  let loadMs = 0;
  let lastErrorCode = null;
  let cachedRecords = null;
  let frameDirty = false;

  function currentDescriptor() {
    if (activeProfileId === CHIP8_PROFILE_ID && baseDesc !== CHIP8_SYSTEM_DESCRIPTOR) {
      return baseDesc;
    }
    const width = typeof cachedRecords?.fb_w === "number" ? cachedRecords.fb_w : undefined;
    const height = typeof cachedRecords?.fb_h === "number" ? cachedRecords.fb_h : undefined;
    return buildChip8Descriptor(activeProfileId, { width, height });
  }

  function hasHost() {
    return Boolean(
      host &&
        typeof host.dispatch === "function" &&
        typeof host.records === "function" &&
        typeof host.snapshot === "function" &&
        typeof host.restore === "function"
    );
  }

  function missingHostResult() {
    lastErrorCode = "missing_vm_host";
    return {
      ok: false,
      code: "missing_vm_host",
      reason: "CHIP-8 adapter requires a real Game.roc VM host bridge",
    };
  }

  function refreshRecords() {
    if (!hasHost()) return null;
    const rec = parseJsonObject(host.records());
    cachedRecords = rec;
    if (rec && typeof rec.error === "string" && rec.error) {
      lastErrorCode = rec.error;
    }
    return rec;
  }

  function validate(romBytes, opts = {}) {
    const rawProf = opts?.profileId ?? activeProfileId ?? CHIP8_PROFILE_ID;
    const resolvedProf = rawProf === "" ? CHIP8_PROFILE_ID : rawProf;
    const spec = getProfileSpec(resolvedProf);
    if (!spec) {
      return {
        ok: false,
        code: "unsupported_profile",
        reason: `Profile '${String(rawProf)}' is not supported (supported: ${CHIP8_SUPPORTED_PROFILES.join(", ")})`,
      };
    }
    if (lockedProfile && resolvedProf !== lockedProfile) {
      return {
        ok: false,
        code: "profile_mismatch",
        reason: `Adapter is locked to profile '${lockedProfile}', cannot validate '${resolvedProf}'`,
      };
    }
    if (!(romBytes instanceof Uint8Array)) {
      return {
        ok: false,
        code: "invalid_rom_type",
        reason: "CHIP-8 ROM bytes must be a Uint8Array",
      };
    }
    if (romBytes.byteLength === 0) {
      return {
        ok: false,
        code: "empty_rom",
        reason: "CHIP-8 ROM must not be empty",
      };
    }
    if (romBytes.byteLength > spec.maxRomBytes) {
      return {
        ok: false,
        code: "rom_too_large",
        reason: `${spec.displayName} ROM is ${romBytes.byteLength} bytes; max size is ${spec.maxRomBytes} bytes`,
      };
    }
    const digest = sha256Hex(romBytes);
    if (typeof opts?.expectedSha256 === "string" && opts.expectedSha256 !== digest) {
      return {
        ok: false,
        code: "digest_mismatch",
        reason: `ROM SHA-256 '${digest}' does not match expected '${opts.expectedSha256}'`,
        digest,
      };
    }
    return {
      ok: true,
      digest,
      sizeBytes: romBytes.byteLength,
      profileId: spec.profileId,
    };
  }

  function load(romBytes, opts = {}) {
    const check = validate(romBytes, opts);
    if (!check.ok) {
      lastErrorCode = check.code;
      return check;
    }
    if (!hasHost()) {
      return missingHostResult();
    }
    const t0 = typeof performance !== "undefined" ? performance.now() : 0;
    const spec = getProfileSpec(check.profileId) ?? CHIP8_PROFILE_LIMITS.chip8;
    const nextCartId =
      typeof opts?.cartId === "string" && opts.cartId.trim()
        ? opts.cartId.trim()
        : `${CHIP8_SYSTEM_ID}/custom`;
    const tickrate = clampTickrate(opts?.tickrate ?? spec.defaultTickrate);
    const cmd = JSON.stringify({
      kind: "LoadHex",
      hex: bytesToUpperHex(romBytes),
      id: nextCartId,
      digest: check.digest,
      profile: check.profileId,
      tickrate,
    });
    host.dispatch(cmd);
    const rec = refreshRecords();
    const err = rec && typeof rec.error === "string" ? rec.error : "";
    if (err) {
      lastErrorCode = err;
      return {
        ok: false,
        code: err,
        reason: `Game.roc refused cartridge load (${err})`,
      };
    }
    if (
      rec?.has_cart !== true ||
      rec?.cart_id !== nextCartId ||
      rec?.cart_profile !== check.profileId
    ) {
      lastErrorCode = "load_failed";
      return {
        ok: false,
        code: "load_failed",
        reason: `Game.roc did not confirm cartridge load for '${nextCartId}' (${check.profileId})`,
      };
    }
    activeProfileId = check.profileId;
    loaded = true;
    paused = true;
    cartId = nextCartId;
    cartDigest = check.digest;
    pinnedRom = new Uint8Array(romBytes);
    frameCount = 0;
    frameDirty = true;
    lastErrorCode = null;
    loadMs = typeof performance !== "undefined" ? Math.max(0, performance.now() - t0) : 0;
    return {
      ok: true,
      cartId,
      digest: cartDigest,
      profileId: activeProfileId,
      sizeBytes: pinnedRom.byteLength,
      tickrate,
      records: rec,
    };
  }

  function pause() {
    paused = true;
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "Pause" }));
      refreshRecords();
    }
    return { ok: true, paused: true, running: false };
  }

  function resume() {
    if (!loaded) {
      lastErrorCode = "no_cartridge";
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    if (!hasHost()) return missingHostResult();
    host.dispatch(JSON.stringify({ kind: "Resume" }));
    const rec = refreshRecords();
    if (rec?.halted) {
      paused = true;
      lastErrorCode = rec.error || "halted";
      return { ok: false, code: lastErrorCode, reason: `VM is halted (${lastErrorCode})` };
    }
    if (rec?.error) {
      paused = true;
      lastErrorCode = rec.error;
      return { ok: false, code: rec.error, reason: `Resume refused (${rec.error})` };
    }
    paused = false;
    lastErrorCode = null;
    return { ok: true, paused: false, running: true, records: rec };
  }

  function step(count = 1) {
    if (!loaded) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    if (!hasHost()) return missingHostResult();
    const n = clampInt(count, 1, CHIP8_MAX_STEP_BURST, 1);
    host.dispatch(JSON.stringify({ kind: "Step", count: n }));
    frameDirty = true;
    const rec = refreshRecords();
    if (rec?.halted) paused = true;
    return { ok: true, stepped: n, records: rec };
  }

  function tickTimer(count = 1) {
    if (!loaded) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    if (!hasHost()) return missingHostResult();
    const n = clampInt(count, 1, CHIP8_MAX_TICK_BURST, 1);
    host.dispatch(JSON.stringify({ kind: "Tick", count: n }));
    const rec = refreshRecords();
    return { ok: true, ticked: n, records: rec };
  }

  function runFrame(opts = {}) {
    if (!loaded) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    if (!hasHost()) return missingHostResult();
    const force = Boolean(opts?.force);
    if (paused && !force) {
      return { ok: true, skipped: true, paused: true, records: cachedRecords };
    }
    host.dispatch(JSON.stringify({ kind: "RunFrame", force }));
    frameCount += 1;
    frameDirty = true;
    const rec = refreshRecords();
    if (rec?.halted) paused = true;
    return { ok: true, skipped: false, frameCount, records: rec };
  }

  function keyDown(key) {
    const code = parseKeyCode(key);
    if (code === null) {
      return { ok: false, code: "invalid_key", reason: `Invalid CHIP-8 hex key: ${String(key)}` };
    }
    if (!hasHost()) return missingHostResult();
    host.dispatch(JSON.stringify({ kind: "KeyDown", key: code }));
    return { ok: true, key: code };
  }

  function keyUp(key) {
    const code = parseKeyCode(key);
    if (code === null) {
      return { ok: false, code: "invalid_key", reason: `Invalid CHIP-8 hex key: ${String(key)}` };
    }
    if (!hasHost()) return missingHostResult();
    host.dispatch(JSON.stringify({ kind: "KeyUp", key: code }));
    return { ok: true, key: code };
  }

  function setInput(input) {
    if (!hasHost()) return missingHostResult();
    if (!input || typeof input !== "object") {
      return { ok: false, code: "invalid_input", reason: "setInput expects an object" };
    }
    if (Array.isArray(input.keys)) {
      for (let k = 0; k < 16; k += 1) {
        const down = Boolean(input.keys[k]);
        host.dispatch(JSON.stringify({ kind: down ? "KeyDown" : "KeyUp", key: k }));
      }
      return { ok: true };
    }
    return { ok: false, code: "invalid_input", reason: "setInput expects { keys: boolean[16] }" };
  }

  function sendText(text) {
    if (typeof text !== "string") {
      return { ok: false, code: "invalid_command", reason: "sendText expects a string" };
    }
    if (!hasHost()) return missingHostResult();
    host.dispatch(text);
    const rec = refreshRecords();
    if (rec) {
      loaded = Boolean(rec.has_cart);
      paused = !rec.running;
      if (typeof rec.cart_profile === "string" && SUPPORTED_PROFILE_SET.has(rec.cart_profile)) {
        activeProfileId = rec.cart_profile;
      }
      if (!loaded) {
        cartId = "";
        cartDigest = "";
        pinnedRom = null;
        if (lockedProfile) activeProfileId = lockedProfile;
      }
    }
    frameDirty = true;
    return { ok: true, records: rec };
  }

  function getFrame() {
    const rawView = hasHost() && typeof host.view === "function" ? host.view() : null;
    const spec = getProfileSpec(activeProfileId) ?? CHIP8_PROFILE_LIMITS.chip8;
    const width = typeof cachedRecords?.fb_w === "number" ? cachedRecords.fb_w : spec.width;
    const height = typeof cachedRecords?.fb_h === "number" ? cachedRecords.fb_h : spec.height;
    const dirty = frameDirty;
    frameDirty = false;
    return {
      width,
      height,
      format: "screen-json-v1",
      dirty,
      view: rawView,
    };
  }

  function resetSameRom() {
    if (!loaded || !pinnedRom) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted to reset" };
    }
    if (!hasHost()) return missingHostResult();
    host.dispatch(JSON.stringify({ kind: "Reset" }));
    paused = true;
    frameCount = 0;
    frameDirty = true;
    lastErrorCode = null;
    const rec = refreshRecords();
    return { ok: true, cartId, digest: cartDigest, profileId: activeProfileId, records: rec };
  }

  function eject() {
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "Eject" }));
      refreshRecords();
    }
    loaded = false;
    paused = true;
    cartId = "";
    cartDigest = "";
    pinnedRom = null;
    activeProfileId = lockedProfile ?? CHIP8_PROFILE_ID;
    frameCount = 0;
    frameDirty = true;
    lastErrorCode = null;
    return { ok: true, ejected: true };
  }

  function snapshot() {
    if (!loaded || !cartDigest || !cartId) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted to snapshot" };
    }
    if (!hasHost()) return missingHostResult();
    const vmSnapshot = host.snapshot();
    if (typeof vmSnapshot !== "string" || !vmSnapshot.trim()) {
      return { ok: false, code: "snapshot_failed", reason: "VM host returned empty snapshot" };
    }
    const snapDoc = parseJsonObject(vmSnapshot);
    const stateVersion =
      snapDoc && (snapDoc.v_ver === 2 || snapDoc.v_ver === 3)
        ? snapDoc.v_ver
        : activeProfileId === CHIP8_PROFILE_ID
          ? 2
          : CHIP8_SAVE_STATE_VERSION;
    const envelope = createSaveEnvelope({
      systemId: CHIP8_SYSTEM_ID,
      profileId: activeProfileId,
      cartId,
      sha256: cartDigest,
      stateVersion,
      payload: { vmSnapshot },
    });
    return { ok: true, envelope };
  }

  function restore(envelope) {
    if (!hasHost()) return missingHostResult();
    const expected = loaded
      ? {
          systemId: CHIP8_SYSTEM_ID,
          profileId: activeProfileId,
          sha256: cartDigest,
          cartId,
        }
      : lockedProfile
        ? {
            systemId: CHIP8_SYSTEM_ID,
            profileId: lockedProfile,
          }
        : {
            systemId: CHIP8_SYSTEM_ID,
          };
    const check = validateSaveEnvelope(envelope, expected);
    if (!check.ok) {
      return check;
    }
    const v = check.value;
    if (!SUPPORTED_PROFILE_SET.has(v.profileId)) {
      return {
        ok: false,
        code: "unsupported_profile",
        reason: `Envelope profile '${String(v.profileId)}' is not supported`,
      };
    }
    if (v.stateVersion > CHIP8_SAVE_STATE_VERSION) {
      return {
        ok: false,
        code: "future_state_version",
        reason: `save stateVersion ${v.stateVersion} exceeds supported ${CHIP8_SAVE_STATE_VERSION}`,
      };
    }
    const vmSnap = v.payload?.vmSnapshot;
    if (typeof vmSnap !== "string" || !vmSnap.trim()) {
      return {
        ok: false,
        code: "invalid_payload",
        reason: "save envelope payload.vmSnapshot must be a non-empty JSON string",
      };
    }
    const snapDoc = parseJsonObject(vmSnap);
    if (!snapDoc) {
      return {
        ok: false,
        code: "invalid_snapshot_json",
        reason: "payload.vmSnapshot is not valid JSON",
      };
    }
    if (snapDoc.v_ver !== 1 && snapDoc.v_ver !== 2 && snapDoc.v_ver !== 3) {
      return {
        ok: false,
        code: "unsupported_snapshot_version",
        reason: `Snapshot v_ver '${String(snapDoc.v_ver)}' is not supported (expected 1, 2, or 3)`,
      };
    }
    const rawSnapProfile = snapDoc.v_ver >= 2 ? (snapDoc.cart_profile ?? "chip8") : "chip8";
    const snapProfile = rawSnapProfile === "" ? "chip8" : rawSnapProfile;
    const snapSpec = getProfileSpec(snapProfile);
    if (!snapSpec) {
      return {
        ok: false,
        code: "unsupported_profile",
        reason: `Snapshot profile '${String(rawSnapProfile)}' is not supported`,
      };
    }
    if ((loaded || lockedProfile) && snapProfile !== activeProfileId) {
      return {
        ok: false,
        code: "profile_mismatch",
        reason: `Snapshot profile '${snapProfile}' does not match active profile '${activeProfileId}'`,
      };
    }
    if (snapProfile !== v.profileId) {
      return {
        ok: false,
        code: "profile_mismatch",
        reason: `Snapshot profile '${snapProfile}' does not match envelope profile '${v.profileId}'`,
      };
    }
    if (snapDoc.v_ver === 3) {
      const v3Check = validateV3SnapshotFields(snapDoc, snapProfile);
      if (!v3Check.ok) {
        return v3Check;
      }
    }
    let decodedCartRom = null;
    if (
      snapDoc.v_ver >= 2 &&
      snapDoc.cart_rom !== undefined &&
      snapDoc.cart_rom !== null &&
      snapDoc.cart_rom !== ""
    ) {
      const romCheck = decodeRomHex(snapDoc.cart_rom, snapSpec.maxRomBytes);
      if (!romCheck.ok) {
        return romCheck;
      }
      decodedCartRom = romCheck.bytes;
    }
    host.restore(vmSnap);
    const rec = refreshRecords();
    if (rec && typeof rec.error === "string" && SNAPSHOT_REFUSAL_ERRORS.has(rec.error)) {
      lastErrorCode = rec.error;
      return {
        ok: false,
        code: rec.error,
        reason: `VM refused snapshot (${rec.error})`,
      };
    }
    const nextLoaded = Boolean(rec?.has_cart ?? false);
    loaded = nextLoaded;
    paused = !rec?.running;
    if (nextLoaded) {
      activeProfileId = snapProfile;
      cartId = v.cartId;
      cartDigest = v.sha256;
      if (decodedCartRom) {
        pinnedRom = decodedCartRom;
      }
    } else {
      activeProfileId = lockedProfile ?? CHIP8_PROFILE_ID;
      cartId = "";
      cartDigest = "";
      pinnedRom = null;
    }
    frameDirty = true;
    lastErrorCode = rec?.error || null;
    return { ok: true, records: rec };
  }

  function getDiagnostics() {
    const desc = currentDescriptor();
    const rec = cachedRecords;
    const rawErr = lastErrorCode ?? (rec?.error ? String(rec.error) : null);
    const safeErr = rawErr ? rawErr.slice(0, 64) : null;
    const memBytes =
      typeof rec?.mem_size === "number" ? rec.mem_size : desc.limits.maxMemoryBytes;
    return {
      runtimeId: desc.runtimeId,
      systemId: desc.systemId,
      profileId: activeProfileId,
      guestHash: cartDigest || null,
      executionTier: tier,
      frameCount,
      loadMs: Number(loadMs.toFixed(3)),
      memBytes,
      cycles: typeof rec?.cycles === "number" ? rec.cycles : 0,
      pc: typeof rec?.pc === "number" ? rec.pc : 0x200,
      timers: typeof rec?.dt === "number" ? rec.dt : 0,
      halted: Boolean(rec?.halted),
      frameDirty,
      paused,
      loaded,
      stepMode: desc.capabilities.stepMode,
      instructionStep: true,
      lastErrorCode: safeErr,
    };
  }

  function decodeHexByteAt(hexStr, byteIdx) {
    const charIdx = byteIdx * 2;
    if (charIdx + 2 > hexStr.length) return 0;
    const val = Number.parseInt(hexStr.slice(charIdx, charIdx + 2), 16);
    return Number.isNaN(val) ? 0 : val & 0xff;
  }

  function getDebugState() {
    const rec = cachedRecords ?? (hasHost() ? refreshRecords() : null);
    if (!loaded || !rec) {
      return {
        pc: 0x200,
        sp: 0,
        registers: {},
        flags: {},
        cycleCount: 0,
        frameCount,
        memorySize: 0,
        vramSize: 0,
        regions: [],
      };
    }
    const registers = {};
    if (Array.isArray(rec.v)) {
      for (let i = 0; i < rec.v.length && i < 16; i++) {
        registers[`V${i.toString(16).toUpperCase()}`] = Number(rec.v[i]) & 0xff;
      }
    }
    registers.I = typeof rec.i === "number" ? rec.i >>> 0 : 0;
    registers.DT = typeof rec.dt === "number" ? rec.dt & 0xff : 0;
    registers.ST = typeof rec.st === "number" ? rec.st & 0xff : 0;
    registers.planes = typeof rec.planes === "number" ? rec.planes : 1;
    registers.pitch = typeof rec.pitch === "number" ? rec.pitch : 64;
    const desc = currentDescriptor();
    const memSize =
      typeof rec.mem_size === "number" && rec.mem_size > 0
        ? rec.mem_size
        : desc.limits.maxMemoryBytes;
    const spec = getProfileSpec(activeProfileId);
    const fbW = typeof rec.fb_w === "number" ? rec.fb_w : spec?.width ?? 64;
    const fbH = typeof rec.fb_h === "number" ? rec.fb_h : spec?.height ?? 32;
    return {
      pc: typeof rec.pc === "number" ? rec.pc >>> 0 : 0x200,
      sp: typeof rec.sp === "number" ? rec.sp >>> 0 : 0,
      registers,
      flags: {
        halted: Boolean(rec.halted),
        hires: Boolean(rec.hires),
        paused,
        profile: activeProfileId,
      },
      cycleCount: typeof rec.cycles === "number" ? rec.cycles : 0,
      frameCount,
      memorySize: memSize,
      vramSize: fbW * fbH,
      regions: [
        { name: "font", offset: 0x0000, size: Math.min(0x0200, memSize) },
        { name: "program_ram", offset: 0x0200, size: Math.max(0, memSize - 0x0200) },
      ],
    };
  }

  function readMemory(offset, length) {
    if (!loaded || !hasHost()) return new Uint8Array(0);
    const desc = currentDescriptor();
    const rec = cachedRecords ?? refreshRecords();
    const memSize =
      typeof rec?.mem_size === "number" && rec.mem_size > 0
        ? rec.mem_size
        : desc.limits.maxMemoryBytes;
    if (!Number.isFinite(offset) || !Number.isFinite(length) || memSize <= 0) {
      return new Uint8Array(0);
    }
    const start = Math.trunc(offset);
    const len = Math.trunc(length);
    if (start < 0 || len <= 0 || start >= memSize) {
      return new Uint8Array(0);
    }
    const end = Math.min(memSize, start + len);
    const out = new Uint8Array(end - start);
    try {
      const snapDoc = parseJsonObject(host.snapshot());
      const memHex = typeof snapDoc?.mem === "string" ? snapDoc.mem : "";
      const decodedBytes = Math.floor(memHex.length / 2);
      const copyEnd = Math.min(end, decodedBytes);
      for (let addr = start; addr < copyEnd; addr++) {
        out[addr - start] = decodeHexByteAt(memHex, addr);
      }
      // Trailing bytes beyond decodedBytes remain zero-padded up to memSize.
      return out;
    } catch {
      return new Uint8Array(0);
    }
  }

  function getVramSnapshot() {
    const spec = getProfileSpec(activeProfileId);
    const rec = cachedRecords;
    const width = typeof rec?.fb_w === "number" ? rec.fb_w : spec?.width ?? 64;
    const height = typeof rec?.fb_h === "number" ? rec.fb_h : spec?.height ?? 32;
    if (!loaded || !hasHost()) {
      return { width, height, pixels: new Uint8Array(0) };
    }
    try {
      const snapDoc = parseJsonObject(host.snapshot());
      const fbHex = typeof snapDoc?.fb === "string" ? snapDoc.fb : "";
      const fb2Hex =
        activeProfileId === "xochip" && typeof snapDoc?.fb2 === "string" ? snapDoc.fb2 : "";
      const totalPixels = width * height;
      const pixels = new Uint8Array(totalPixels);
      for (let i = 0; i < totalPixels; i++) {
        const byteIdx = i >> 3;
        const bitShift = 7 - (i & 7);
        const p0 = (decodeHexByteAt(fbHex, byteIdx) >> bitShift) & 1;
        const p1 = fb2Hex ? (decodeHexByteAt(fb2Hex, byteIdx) >> bitShift) & 1 : 0;
        pixels[i] = p0 | (p1 << 1);
      }
      return { width, height, pixels };
    } catch {
      return { width, height, pixels: new Uint8Array(0) };
    }
  }

  return Object.freeze({
    describe: currentDescriptor,
    validate,
    load,
    runFrame,
    step,
    tickTimer,
    setInput,
    keyDown,
    keyUp,
    sendText,
    getFrame,
    pause,
    resume,
    resetSameRom,
    eject,
    snapshot,
    restore,
    getDiagnostics,
    getRecords: () => cachedRecords,
    getDebugState,
    readMemory,
    getVramSnapshot,
  });
}

export function createAdapter(options) {
  if (options === undefined || options === null || typeof options !== "object") {
    return createChip8Adapter();
  }
  if (Array.isArray(options)) {
    return createChip8Adapter();
  }
  const isDirectDescriptor =
    !("descriptor" in options) &&
    !("systemDescriptor" in options) &&
    !("host" in options) &&
    !("executionTier" in options) &&
    ("limits" in options ||
      "capabilities" in options ||
      "license" in options ||
      "cabinetRoute" in options ||
      "displayName" in options);
  if (isDirectDescriptor) {
    const checked = assertDescriptorForSystem(options, CHIP8_SUPPORTED_PROFILES, "CHIP-8");
    const prof = SUPPORTED_PROFILE_SET.has(checked.profileId)
      ? checked.profileId
      : checked.systemId;
    return createChip8Adapter({ descriptor: checked, profileId: prof });
  }

  const rawHost = options.host;
  const rawTier = options.executionTier;
  const rawSystemDescriptor = options.systemDescriptor;
  const rawDescriptor = options.descriptor;
  const rawProfileId = options.profileId;
  const rawSystemId = options.systemId;

  if (rawSystemId !== undefined && !SUPPORTED_PROFILE_SET.has(rawSystemId)) {
    throw new Error(
      `Unsupported systemId '${formatSafeSystemIdLabel(rawSystemId)}' for CHIP-8 adapter`,
    );
  }
  let checkedDesc;
  const chosenDesc =
    rawSystemDescriptor !== undefined ? rawSystemDescriptor : rawDescriptor;
  if (rawSystemDescriptor !== undefined && rawDescriptor !== undefined) {
    assertDescriptorForSystem(rawDescriptor, CHIP8_SUPPORTED_PROFILES, "CHIP-8");
  }
  if (chosenDesc !== undefined) {
    checkedDesc = assertDescriptorForSystem(chosenDesc, CHIP8_SUPPORTED_PROFILES, "CHIP-8");
    if (rawSystemId !== undefined && checkedDesc.systemId !== rawSystemId) {
      throw new Error(
        `Unsupported systemId '${formatSafeSystemIdLabel(rawSystemId)}' for CHIP-8 adapter`,
      );
    }
  }
  const normalized = {};
  if (rawHost !== undefined) normalized.host = rawHost;
  if (rawTier !== undefined) normalized.executionTier = rawTier;
  if (checkedDesc !== undefined) normalized.descriptor = checkedDesc;
  if (rawProfileId !== undefined) {
    normalized.profileId = rawProfileId;
  } else if (rawSystemId !== undefined) {
    normalized.profileId = rawSystemId;
  } else if (checkedDesc !== undefined && SUPPORTED_PROFILE_SET.has(checkedDesc.profileId)) {
    normalized.profileId = checkedDesc.profileId;
  }
  return createChip8Adapter(normalized);
}
