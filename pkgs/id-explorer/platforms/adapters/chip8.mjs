// CHIP-8 System Adapter (Contract #3, Epic #31813 M3-B1 #31684).
//
// Thin Contract #3 wrapper around a single real `pkgs/id/apps/chip8/game/Game.roc`
// VM host bridge (`dispatch`, `records`, `snapshot`, `restore`, `view`).
//
// Zero opcode duplication: every instruction, timer tick, reset, eject, and
// snapshot executes inside the Roc VM. When no host bridge is supplied, all
// execution methods fail closed with `missing_vm_host` rather than faking results.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import { deepFreeze } from "../system-registry.mjs";

export const CHIP8_SYSTEM_ID = "chip8";
export const CHIP8_PROFILE_ID = "chip8";
export const CHIP8_MAX_ROM_BYTES = 3584;
export const CHIP8_MEM_BYTES = 4096;
export const CHIP8_DEFAULT_TICKRATE = 10;
export const CHIP8_MAX_TICKRATE = 1000;
export const CHIP8_MAX_STEP_BURST = 10000;
export const CHIP8_MAX_TICK_BURST = 600;
export const CHIP8_SAVE_STATE_VERSION = 2;

const SNAPSHOT_REFUSAL_ERRORS = new Set([
  "unsupported_profile",
  "invalid_rom_hex",
  "rom_too_large",
  "invalid_snapshot",
  "unsupported_snapshot_version",
]);

export const CHIP8_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: CHIP8_SYSTEM_ID,
  profileId: CHIP8_PROFILE_ID,
  displayName: "CHIP-8",
  runtimeId: "chip8-roc",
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

function decodeRomHex(text) {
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
  if (byteLen > CHIP8_MAX_ROM_BYTES) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `Snapshot cart_rom is ${byteLen} bytes; max base size is ${CHIP8_MAX_ROM_BYTES} bytes`,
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
} = {}) {
  const desc = descriptor ?? CHIP8_SYSTEM_DESCRIPTOR;
  const tier =
    typeof executionTier === "string" && executionTier.trim()
      ? executionTier.trim().slice(0, 32)
      : host && typeof host.executionTier === "string" && host.executionTier.trim()
        ? host.executionTier.trim().slice(0, 32)
        : "roc-unattached";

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
    const profileId = opts?.profileId ?? CHIP8_PROFILE_ID;
    if (profileId !== "" && profileId !== CHIP8_PROFILE_ID) {
      return {
        ok: false,
        code: "unsupported_profile",
        reason: `Profile '${String(profileId)}' is not supported yet (pending #31680 conformance)`,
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
    if (romBytes.byteLength > CHIP8_MAX_ROM_BYTES) {
      return {
        ok: false,
        code: "rom_too_large",
        reason: `CHIP-8 ROM is ${romBytes.byteLength} bytes; max base size is ${CHIP8_MAX_ROM_BYTES} bytes`,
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
      profileId: CHIP8_PROFILE_ID,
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
    const nextCartId =
      typeof opts?.cartId === "string" && opts.cartId.trim()
        ? opts.cartId.trim()
        : `${CHIP8_SYSTEM_ID}/custom`;
    const tickrate = clampTickrate(opts?.tickrate);
    const cmd = JSON.stringify({
      kind: "LoadHex",
      hex: bytesToUpperHex(romBytes),
      id: nextCartId,
      digest: check.digest,
      profile: CHIP8_PROFILE_ID,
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
      profileId: CHIP8_PROFILE_ID,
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
      if (!loaded) {
        cartId = "";
        cartDigest = "";
        pinnedRom = null;
      }
    }
    frameDirty = true;
    return { ok: true, records: rec };
  }

  function getFrame() {
    const rawView = hasHost() && typeof host.view === "function" ? host.view() : null;
    const dirty = frameDirty;
    frameDirty = false;
    return {
      width: 64,
      height: 32,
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
    return { ok: true, cartId, digest: cartDigest, records: rec };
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
    const envelope = createSaveEnvelope({
      systemId: CHIP8_SYSTEM_ID,
      profileId: CHIP8_PROFILE_ID,
      cartId,
      sha256: cartDigest,
      stateVersion: CHIP8_SAVE_STATE_VERSION,
      payload: { vmSnapshot },
    });
    return { ok: true, envelope };
  }

  function restore(envelope) {
    if (!hasHost()) return missingHostResult();
    const expected = loaded
      ? {
          systemId: CHIP8_SYSTEM_ID,
          profileId: CHIP8_PROFILE_ID,
          sha256: cartDigest,
          cartId,
        }
      : {
          systemId: CHIP8_SYSTEM_ID,
          profileId: CHIP8_PROFILE_ID,
        };
    const check = validateSaveEnvelope(envelope, expected);
    if (!check.ok) {
      return check;
    }
    const v = check.value;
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
    if (snapDoc.v_ver !== 1 && snapDoc.v_ver !== 2) {
      return {
        ok: false,
        code: "unsupported_snapshot_version",
        reason: `Snapshot v_ver '${String(snapDoc.v_ver)}' is not supported (expected 1 or 2)`,
      };
    }
    const snapProfile = snapDoc.v_ver === 2 ? (snapDoc.cart_profile ?? "chip8") : "chip8";
    if (snapProfile !== "" && snapProfile !== CHIP8_PROFILE_ID) {
      return {
        ok: false,
        code: "unsupported_profile",
        reason: `Snapshot profile '${String(snapProfile)}' is not supported (pending #31680 conformance)`,
      };
    }
    let decodedCartRom = null;
    if (
      snapDoc.v_ver === 2 &&
      snapDoc.cart_rom !== undefined &&
      snapDoc.cart_rom !== null &&
      snapDoc.cart_rom !== ""
    ) {
      const romCheck = decodeRomHex(snapDoc.cart_rom);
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
      cartId = v.cartId;
      cartDigest = v.sha256;
      if (decodedCartRom) {
        pinnedRom = decodedCartRom;
      }
    } else {
      cartId = "";
      cartDigest = "";
      pinnedRom = null;
    }
    frameDirty = true;
    lastErrorCode = rec?.error || null;
    return { ok: true, records: rec };
  }

  function getDiagnostics() {
    const rec = cachedRecords;
    const rawErr = lastErrorCode ?? (rec?.error ? String(rec.error) : null);
    const safeErr = rawErr ? rawErr.slice(0, 64) : null;
    return {
      runtimeId: desc.runtimeId,
      systemId: desc.systemId,
      profileId: desc.profileId,
      guestHash: cartDigest || null,
      executionTier: tier,
      frameCount,
      loadMs: Number(loadMs.toFixed(3)),
      memBytes: CHIP8_MEM_BYTES,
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

  return Object.freeze({
    describe: () => desc,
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
  });
}
