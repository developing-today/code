// Shared System Console Shell SPA (/try/system/<systemId>/[cart/<slug>/]).
//
// Integrates all 25 registered systems from system-registry.mjs, real positive
// fixtures & Zig WASM cores under /try/platforms/fixtures/, console-switcher.mjs
// routing & save isolation, chip8-console.mjs catalog/profiles, live privacy-safe
// diagnostics-panel.mjs, and structured commercial-safe notices-panel.mjs.

import { defaultRegistry } from "../platforms/system-registry.mjs";
import { bindSidebarToggle } from "../src/ui-layout-prefs.mjs";
import { startPlayerPresence } from "../community/presence.mjs";
import {
  buildCartRoute,
  buildSystemRoute,
  parseConsoleRoute,
} from "../platforms/console-switcher.mjs";
import {
  buildPersonalBestKey,
  createMemoryPersonalBestStore,
  createMemorySaveStore,
  createPersonalBestEnvelope,
  upsertPersonalBestRecord,
  validatePersonalBestEnvelope,
} from "../platforms/save-envelope.mjs";
import {
  createRecordedAdapter,
  encodeVmReplayToRunFrames,
} from "../platforms/vm-replay.mjs";
import { findWatchDescriptor } from "../platforms/vm-watch.mjs";
import {
  computeKda,
  formatMetricValue,
  getBoardSpec,
  isPoolExcludedScope,
  isVerifiedTier,
  listBoardSpecs,
  normalizeVerificationTier,
} from "../src/board-specs.mjs";
import {
  buildChip8DeepLink,
  getChip8Profile,
  extractCartridgeSlug,
} from "../platforms/chip8-console.mjs";
import {
  buildDiagnosticSnapshot,
  observeHostedTiming,
  renderDiagnosticsDom,
} from "../platforms/diagnostics-panel.mjs";
import {
  buildRegistryFallbackNotices,
  loadNotices,
  renderNoticesDom,
} from "../platforms/notices-panel.mjs";
import { sha256Hex } from "../platforms/sha256.mjs";
import {
  createDebuggerController,
  createDebuggerPanelView,
  formatHexAddress,
  renderDebuggerDom,
} from "./debugger-panel.mjs";
import { createControllerPad } from "./controller-pad.mjs";
import { createVmAudioController } from "./vm-audio.mjs";

const FIXTURE_FILES = Object.freeze({
  wasm4: [
    { slug: "beacon", cartridgeId: "wasm4/beacon", title: "Beacon", file: "beacon.wasm" },
    { slug: "counter-save", cartridgeId: "wasm4/counter-save", title: "Counter Save", file: "counter-save.wasm" },
  ],
  tic80: [{ slug: "beacon", cartridgeId: "tic80/beacon", title: "Beacon", file: "beacon.tic" }],
  uxn: [{ slug: "beacon", cartridgeId: "uxn/beacon", title: "Beacon", file: "beacon.rom" }],
  zmachine: [
    { slug: "beacon-z3", cartridgeId: "zmachine/beacon-z3", title: "Beacon Station (v3)", file: "beacon.z3" },
    { slug: "beacon-z5", cartridgeId: "zmachine/beacon-z5", title: "Beacon Station (v5)", file: "beacon.z5" },
  ],
  glulx: [
    { slug: "beacon-ulx", cartridgeId: "glulx/beacon-ulx", title: "Beacon Observatory (.ulx)", file: "beacon.ulx" },
    { slug: "beacon-gblorb", cartridgeId: "glulx/beacon-gblorb", title: "Beacon Observatory (.gblorb)", file: "beacon.gblorb" },
  ],
  pico8: [{ slug: "beacon", cartridgeId: "pico8/beacon", title: "Beacon", file: "beacon.p8" }],
  microw8: [
    { slug: "beacon-wasm", cartridgeId: "microw8/beacon-wasm", title: "Beacon (.wasm)", file: "beacon.wasm" },
    { slug: "beacon-uw8", cartridgeId: "microw8/beacon-uw8", title: "Beacon (.uw8)", file: "beacon.uw8" },
  ],
  pyxel: [{ slug: "beacon", cartridgeId: "pyxel/beacon", title: "Beacon", file: "beacon.pyxapp" }],
  vircon32: [{ slug: "beacon", cartridgeId: "vircon32/beacon", title: "Beacon", file: "beacon.v32" }],
  liko12: [{ slug: "scout", cartridgeId: "liko12/scout", title: "Scout", file: "scout.lk12" }],
  zzt: [{ slug: "beacon-hall", cartridgeId: "zzt/beacon-hall", title: "Beacon Hall", file: "beacon_hall.zzt" }],
  "makecode-arcade": [
    { slug: "sprite-dash", cartridgeId: "makecode-arcade/sprite-dash", title: "Sprite Dash", file: "sprite_dash.mkcd" },
  ],
  "lowres-nx": [{ slug: "starbox", cartridgeId: "lowres-nx/starbox", title: "Starbox", file: "starbox.nx" }],
  nes: [{ slug: "homebrew", cartridgeId: "nes/homebrew", title: "Beacon NES", file: "homebrew.nes" }],
  gb: [{ slug: "homebrew-beacon", cartridgeId: "gb/homebrew-beacon", title: "Homebrew Beacon (DMG)", file: "homebrew.gb" }],
  gbc: [{ slug: "homebrew-prism", cartridgeId: "gbc/homebrew-prism", title: "Homebrew Prism (CGB)", file: "homebrew.gbc" }],
  gba: [{ slug: "homebrew-beacon", cartridgeId: "gba/homebrew-beacon", title: "Homebrew Beacon (GBA)", file: "homebrew.gba" }],
  dos: [{ slug: "homebrew-vga-beacon", cartridgeId: "dos/homebrew-vga-beacon", title: "VGA Beacon (DOS .COM)", file: "homebrew.com" }],
  snes: [
    { slug: "homebrew-beacon", cartridgeId: "snes/homebrew-beacon", title: "Homebrew Beacon (SNES .sfc)", file: "homebrew.sfc" },
    { slug: "homebrew-beacon-smc", cartridgeId: "snes/homebrew-beacon-smc", title: "Homebrew Beacon (SNES .smc)", file: "homebrew.smc" },
  ],
  genesis: [{ slug: "homebrew-beacon", cartridgeId: "genesis/homebrew-beacon", title: "Homebrew Beacon (Genesis / Mega Drive)", file: "homebrew.md" }],
  psx: [{ slug: "homebrew-beacon", cartridgeId: "psx/homebrew-beacon", title: "Homebrew Beacon (PSX)", file: "homebrew.exe" }],
  n64: [{ slug: "homebrew-beacon", cartridgeId: "n64/homebrew-beacon", title: "Homebrew Beacon (N64)", file: "homebrew.z64" }],
});

const CORE_WASM_PATHS = Object.freeze({
  nes: { url: "/try/platforms/fixtures/nes/core/nes_core.wasm", optionKey: "wasmBytes" },
  gb: { url: "/try/platforms/fixtures/gb/core/gb_core.wasm", optionKey: "coreWasm" },
  gbc: { url: "/try/platforms/fixtures/gb/core/gb_core.wasm", optionKey: "coreWasm", extra: { systemId: "gbc" } },
  gba: { url: "/try/platforms/fixtures/gba/core/gba_core.wasm", optionKey: "coreWasmBytes" },
  dos: { url: "/try/platforms/fixtures/dos/core/dos_core.wasm", optionKey: "coreWasmBytes" },
  snes: { url: "/try/platforms/fixtures/snes/core/snes_core.wasm", optionKey: "coreWasmBytes" },
  genesis: { url: "/try/platforms/fixtures/genesis/core/genesis_core.wasm", optionKey: "coreWasmBytes" },
  psx: { url: "/try/platforms/fixtures/psx/core/psx_core.wasm", optionKey: "coreWasmBytes" },
  n64: { url: "/try/platforms/fixtures/n64/core/n64_core.wasm", optionKey: "coreWasmBytes" },
  uxn: { url: "/try/platforms/fixtures/uxn/core/uxn_core.wasm", optionKey: "coreWasmBytes" },
  vircon32: { url: "/try/platforms/fixtures/vircon32/core/vircon32_core.wasm", optionKey: "coreWasmBytes" },
  zmachine: { url: "/try/platforms/fixtures/zmachine/core/zmachine_core.wasm", optionKey: "coreWasmBytes" },
  glulx: { url: "/try/platforms/fixtures/glulx/core/glulx_core.wasm", optionKey: "coreWasmBytes" },
  chip8: { url: "/try/platforms/fixtures/chip8/core/chip8_core.wasm", optionKey: "coreWasmBytes" },
  superchip: { url: "/try/platforms/fixtures/chip8/core/chip8_core.wasm", optionKey: "coreWasmBytes" },
  xochip: { url: "/try/platforms/fixtures/chip8/core/chip8_core.wasm", optionKey: "coreWasmBytes" },
  zzt: { url: "/try/platforms/fixtures/zzt/core/zzt_core.wasm", optionKey: "coreWasmBytes" },
  "makecode-arcade": { url: "/try/platforms/fixtures/makecode-arcade/core/makecode_arcade_core.wasm", optionKey: "coreWasmBytes" },
  "lowres-nx": { url: "/try/platforms/fixtures/lowres-nx/core/lowres_nx_core.wasm", optionKey: "coreWasmBytes" },
  tic80: { url: "/try/platforms/fixtures/tic80/core/tic80_core.wasm", optionKey: "coreWasmBytes" },
  pico8: { url: "/try/platforms/fixtures/pico8/core/pico8_core.wasm", optionKey: "coreWasmBytes" },
  liko12: { url: "/try/platforms/fixtures/liko12/core/liko12_core.wasm", optionKey: "coreWasmBytes" },
  pyxel: { url: "/try/platforms/fixtures/pyxel/core/pyxel_core.wasm", optionKey: "coreWasmBytes" },
});

const CHIP8_SMOKE_FIXTURES = Object.freeze({
  chip8: Object.freeze({
    slug: "base-smoke",
    cartridgeId: "chip8/base-smoke",
    systemId: "chip8",
    profileId: "chip8",
    title: "Base CHIP-8 Smoke",
    spdx: "MIT",
    sizeBytes: 24,
    sha256: "96c546d1ecc50776a5634562392eb94fec3f1cad888a124103b54fc3f83d44dc",
    url: "/try/platforms/fixtures/chip8/base_smoke.ch8",
  }),
  superchip: Object.freeze({
    slug: "schip-hires-smoke",
    cartridgeId: "superchip/schip-hires-smoke",
    systemId: "superchip",
    profileId: "superchip",
    title: "Super-CHIP Hi-Res Smoke",
    spdx: "MIT",
    sizeBytes: 72,
    sha256: "8103f921655679445dbed529497ee0860a61402b60b90941b77385e8c4bebec7",
    url: "/try/platforms/fixtures/chip8/schip_hires_smoke.ch8",
  }),
  xochip: Object.freeze({
    slug: "xochip-dualplane-smoke",
    cartridgeId: "xochip/xochip-dualplane-smoke",
    systemId: "xochip",
    profileId: "xochip",
    title: "XO-CHIP Dual-Plane Smoke",
    spdx: "MIT",
    sizeBytes: 46,
    sha256: "ddb438fde099c682ba34022286db39b13911db28a2a38d4dfa9be550e87d7762",
    url: "/try/platforms/fixtures/chip8/xochip_dualplane_smoke.ch8",
  }),
});

const CHIP8_SYSTEMS = new Set(["chip8", "superchip", "xochip"]);
const CH8_FILENAME_RE = /^[A-Za-z0-9._-]+\.ch8$/;
const SHA256_RE = /^[0-9a-f]{64}$/;
const SHA256_PREFIX_RE = /^[0-9a-f]{4,64}$/;
const adapterModuleCache = new Map();
const coreBytesCache = new Map();
const publishedCartsCache = new Map();
const saveStore = createMemorySaveStore({ maxEntries: 128 });
const pbStore = createMemoryPersonalBestStore({ maxEntries: 256 });
const debuggerController = createDebuggerController({ open: false, pageSize: 256, throttleMs: 100 });

export const FIRST_LOAD_NOTICE_STORAGE_KEY = "id.hideFirstLoadNotice";
const CART_SLUG_QUERY_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const APP_ID_QUERY_RE = /^[a-zA-Z0-9._:/-]{1,128}$/;
const UNSAFE_URL_CONTROL_RE = /[\u0000-\u001f\u007f]/;
const BRANCH_OR_TAG_REF_RE = /\/(?:blob|tree|raw)\/(?:main|master|refs\/heads|refs\/tags)(?:\/|$)/i;
const GITHUB_COMMIT_PIN_RE = /^\/[^/]+\/[^/]+\/(?:blob|tree|raw)\/[0-9a-f]{40}(?:\/|$)/;
const RAW_GITHUB_COMMIT_PIN_RE = /^\/[^/]+\/[^/]+\/[0-9a-f]{40}\//;
const CHIP8_KEY_MAP = Object.freeze({
  "1": "1", "2": "2", "3": "3", "4": "c",
  q: "4", w: "5", e: "6", r: "d",
  a: "7", s: "8", d: "9", f: "e",
  z: "a", x: "0", c: "b", v: "f",
  "0": "0", "5": "5", "6": "6", "7": "7", "8": "8", "9": "9",
  b: "b",
  ArrowUp: "2", ArrowDown: "8", ArrowLeft: "4", ArrowRight: "6",
});
const SYSTEM_VERIFICATION_TIER_LABELS = Object.freeze(
  Object.assign(Object.create(null), {
    verified_roc: "Verified · Roc",
    verified_replay: "Verified · Replay",
    verified_ram_watch: "Verified · RAM Watch",
    verified_host_abi: "Verified · Host ABI",
    self_reported: "Self-reported",
  }),
);

const ZERO_IMPACT_TELEMETRY_SYSTEMS = new Set([
  "wasm4",
  "microw8",
  "pico8",
  "tic80",
  "liko12",
  "pyxel",
  "lowres-nx",
  "makecode-arcade",
]);
const INLINE_ROM_BASE64_MAX_BYTES = 4 * 1024 * 1024;
const BINARY_ROM_UPLOAD_MAX_BYTES = 16 * 1024 * 1024;

let vendoredCartsPromise = null;
let rocAppsPromise = null;
let allPublishedCartsPromise = null;
let activeSystem = null;
let rawActiveAdapter = null;
let activeAdapter = null;
let activeCoreWasmSha256 = null;
let activeWatchDescriptor = null;
let activeReplayBoardId = "main";
let activeCartEntry = null;
let activeCartDigest = null;
let activeCartBytes = null;
let activeFirstLoadNoticeHandle = null;
let lastNoticedLoadKey = null;
const vmTelemetryUserOverrides = new Map();
let userToggledSelfReportedForScope = null;
let lastLeaderboardScope = null;
let replaySubmitInFlight = false;
let lastAutoSubmittedReplayKey = null;
let lastObservedWatchTerminal = false;
let lastObservedWatchLevel = null;
let activeCatalogState = {
  sys: null,
  builtIn: [],
  published: [],
  vendored: [],
  vendoredAll: [],
  rocApps: [],
  publishedAll: [],
  framingParams: null,
  onLoadEntry: null,
};
let catalogScope = "current";
let catalogDisplayLimit = 60;
const CATALOG_PAGE_SIZE = 60;
let runningTimer = null;
let keyboardWired = false;
const pressedKeys = new Set();
const keyboardPressedKeys = new Set();
let controllerPad = null;
let controllerVisible = true;
let gamepadRafId = null;
let debuggerPanelView = null;
let scrubberDragging = false;
let leaderboardAbort = null;
let supportMode = "supported";
let degradedReason = null;
let lastColdLaunchMs = null;
let lastFrameMs = null;
let lastGuestMs = null;
let lastRenderMs = null;
let lastSaveMs = null;
let switchSeq = 0;
let activeLoadSeq = 0;
let audioLifecycleWired = false;
const vmAudio = createVmAudioController({
  onUnderrun() {
    if (typeof document !== "undefined") {
      renderDiagnostics();
    }
  },
});

function drainAdapterAudio(adapter, systemId) {
  if (!adapter) return;
  if (typeof adapter.getAudioPcm === "function") {
    vmAudio.pushPcm(adapter.getAudioPcm());
  }
  if (systemId && typeof adapter.getAudioEvents === "function") {
    vmAudio.pushEvents(systemId, adapter.getAudioEvents());
  }
}

function syncAudioControlsUi() {
  if (typeof document === "undefined") return;
  const st = vmAudio.getState();
  const muteBtn = $("btn-audio-mute");
  if (muteBtn) {
    muteBtn.setAttribute("aria-pressed", String(st.muted));
    muteBtn.textContent = st.muted ? "Unmute" : "Mute";
  }
  const volInput = $("audio-volume");
  if (volInput) {
    const pct = String(Math.round(st.volume * 100));
    if (volInput.value !== pct) volInput.value = pct;
  }
}

function $(id) {
  return document.getElementById(id);
}

/**
 * Extract allowlisted Super cabinet framing params (`return=super`, `cabinet=1`)
 * before invoking strict `parseConsoleRoute` (which only accepts `sha256`).
 * Any untrusted values for `return` or `cabinet` are stripped and never reflected.
 */
export function stripCabinetFraming(search) {
  if (!search) return { cleanSearch: "", framingParams: new URLSearchParams() };
  const raw = search.startsWith("?") ? search.slice(1) : search;
  const params = new URLSearchParams(raw);
  const framingParams = new URLSearchParams();
  if (params.has("return")) {
    if (params.get("return") === "super") {
      framingParams.set("return", "super");
    }
    params.delete("return");
  }
  if (params.has("cabinet")) {
    if (params.get("cabinet") === "1") {
      framingParams.set("cabinet", "1");
    }
    params.delete("cabinet");
  }
  const rest = params.toString();
  return { cleanSearch: rest ? `?${rest}` : "", framingParams };
}

/**
 * Extract Launchpad cartridge launch query params (`?cart=<slug>&appId=<id>`)
 * alongside cabinet framing params BEFORE invoking strict `parseConsoleRoute()`.
 */
export function extractLaunchQueryParams(search) {
  const { cleanSearch: afterFraming, framingParams } = stripCabinetFraming(search);
  if (!afterFraming) {
    return { cleanSearch: "", framingParams, cartSlug: null, appId: null, rocAppId: null };
  }
  const raw = afterFraming.startsWith("?") ? afterFraming.slice(1) : afterFraming;
  const params = new URLSearchParams(raw);
  let cartSlug = null;
  let appId = null;
  let rocAppId = null;

  if (params.has("cart")) {
    const val = (params.get("cart") || "").trim().toLowerCase();
    if (CART_SLUG_QUERY_RE.test(val)) {
      cartSlug = val;
    }
    params.delete("cart");
  }
  if (params.has("appId")) {
    const val = (params.get("appId") || "").trim();
    if (APP_ID_QUERY_RE.test(val)) {
      appId = val;
    }
    params.delete("appId");
  }
  if (params.has("app")) {
    const val = (params.get("app") || "").trim();
    if (APP_ID_QUERY_RE.test(val)) {
      rocAppId = val;
    }
    params.delete("app");
  }

  const rest = params.toString();
  return {
    cleanSearch: rest ? `?${rest}` : "",
    framingParams,
    cartSlug,
    appId,
    rocAppId,
  };
}

/**
 * Sanitize a local filename into a safe kebab-case cartridge slug.
 */
export function sanitizeLocalFilenameToSlug(filename) {
  if (typeof filename !== "string" || !filename.trim()) return "local-cart";
  const base = filename.split(/[/\\]/).pop() || "";
  const withoutExt = base.replace(/\.[^.]+$/, "");
  const slug = withoutExt
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return slug || "local-cart";
}

/**
 * Construct local cartridge metadata for user-uploaded bytes (never manifest-pinned).
 */
export function buildLocalCartridgeEntry(bytes, filename, sys) {
  if (!(bytes instanceof Uint8Array) || bytes.byteLength === 0) {
    return { ok: false, code: "empty_file", reason: "Uploaded file is empty." };
  }
  const maxBytes = sys?.limits?.maxRomBytes ?? sys?.limits?.maxCartridgeBytes;
  if (Number.isInteger(maxBytes) && maxBytes > 0 && bytes.byteLength > maxBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `Uploaded file (${bytes.byteLength} B) exceeds ${sys.displayName || sys.systemId} limit (${maxBytes} B).`,
    };
  }
  const slug = sanitizeLocalFilenameToSlug(filename);
  const systemId = sys?.systemId || "unknown";
  const profileId = sys?.profileId || systemId;
  const digest = sha256Hex(bytes);
  const safeName =
    typeof filename === "string" && filename.trim()
      ? filename.split(/[/\\]/).pop().trim()
      : "Local Cartridge";

  return {
    ok: true,
    entry: {
      isLocal: true,
      isPublished: false,
      slug,
      cartridgeId: `${systemId}/local-${slug}`,
      systemId,
      profileId,
      title: safeName,
      sha256: digest,
      sizeBytes: bytes.byteLength,
      spdx: "local-upload",
      url: null,
    },
    digest,
  };
}

/**
 * Validate and load a user-uploaded local cartridge through an adapter without
 * requiring a pre-pinned manifest SHA-256. Save isolation is keyed by sha256Hex(bytes).
 */
export async function loadLocalCartridgeWithAdapter({ adapter, bytes, filename, sys }) {
  if (!adapter || typeof adapter.validate !== "function" || typeof adapter.load !== "function") {
    return { ok: false, code: "no_adapter", reason: "Active console adapter is unavailable." };
  }
  const built = buildLocalCartridgeEntry(bytes, filename, sys);
  if (!built.ok) return built;

  const { entry } = built;
  const val = adapter.validate(bytes, {
    cartId: entry.cartridgeId,
    profileId: entry.profileId,
  });
  if (val && val.ok === false) {
    return {
      ok: false,
      code: val.code || "invalid_rom",
      reason: val.reason || val.code || "invalid_rom",
    };
  }

  const loadRes = await adapter.load(bytes, {
    cartId: entry.cartridgeId,
    profileId: entry.profileId,
  });
  if (loadRes && loadRes.ok === false) {
    return {
      ok: false,
      code: loadRes.code || "load_failed",
      reason: loadRes.reason || loadRes.code || "load_failed",
    };
  }

  const valid64Hex = (v) =>
    typeof v === "string" && SHA256_RE.test(v.toLowerCase()) ? v.toLowerCase() : null;
  const digest = valid64Hex(loadRes?.digest) || valid64Hex(val?.digest) || entry.sha256;

  return {
    ok: true,
    entry: { ...entry, sha256: digest },
    digest,
  };
}

/**
 * Extract normalized published cartridges (`kind === "cartridge"`) for `systemId`
 * from Launchpad `/try/store/api` response payloads.
 */
export function extractPublishedCartridgesFromStore(payload, systemId) {
  const listings = Array.isArray(payload)
    ? payload
    : Array.isArray(payload?.listings)
      ? payload.listings
      : [];
  const out = [];
  for (const item of listings) {
    if (!item || typeof item !== "object") continue;
    if (item.kind !== "cartridge") continue;
    const itemSystemId = item.systemId || item.cartridge?.systemId || null;
    if (systemId && itemSystemId !== systemId) continue;
    const appId = typeof item.id === "string" && item.id.trim() ? item.id.trim() : null;
    if (!appId) continue;
    const rawSlugCandidate =
      typeof item.cartridgeSlug === "string" && item.cartridgeSlug.trim()
        ? item.cartridgeSlug.trim().toLowerCase()
        : typeof item.slug === "string" && item.slug.trim()
          ? item.slug.trim().toLowerCase()
          : extractCartridgeSlug(item.cartridgeId || appId);
    const safeSlug = CART_SLUG_QUERY_RE.test(rawSlugCandidate)
      ? rawSlugCandidate
      : sanitizeLocalFilenameToSlug(rawSlugCandidate || appId);
    const cartridgeId =
      typeof item.cartridgeId === "string" && item.cartridgeId.trim()
        ? item.cartridgeId.trim()
        : `${itemSystemId || systemId}/${safeSlug}`;
    const rawSha = item.cartridgeSha256 || item.sha256 || null;
    const safeSha256 =
      typeof rawSha === "string" && SHA256_RE.test(rawSha.trim().toLowerCase())
        ? rawSha.trim().toLowerCase()
        : null;
    const rawRomUrl = item.romUrl || item.cartridgeUrl || item.url || null;
    const safeRomUrl = sanitizeCartridgeRomUrl(rawRomUrl);
    const rawEnableTelemetry =
      typeof item.enableTelemetry === "boolean"
        ? item.enableTelemetry
        : typeof item.cartridge?.enableTelemetry === "boolean"
          ? item.cartridge.enableTelemetry
          : typeof item.launch?.enableTelemetry === "boolean"
            ? item.launch.enableTelemetry
            : item.quirks?.idTelemetryV1 === true ||
                item.cartridge?.quirks?.idTelemetryV1 === true ||
                item.launch?.quirks?.idTelemetryV1 === true
              ? true
              : undefined;
    out.push({
      slug: safeSlug,
      cartridgeId,
      systemId: itemSystemId || systemId,
      profileId: item.profileId || item.cartridge?.profileId || itemSystemId || systemId,
      title: item.title || item.name || appId,
      author: item.author || item.creator || "",
      description: item.description || "",
      spdx: item.spdx || item.license || "unknown",
      sha256: safeSha256,
      url: safeRomUrl,
      appId,
      appUrl: `/try/store/?id=${encodeURIComponent(appId)}`,
      isPublished: true,
      source: "published",
      upstreamUrl: sanitizeCommitPinnedUrl(item.upstreamUrl || item.upstreamSourceUrl),
      vendorUrl: sanitizeCommitPinnedUrl(item.vendorUrl),
      licenseUrl: sanitizeCommitPinnedUrl(item.licenseUrl),
      licenseFile:
        typeof item.licenseFile === "string" && item.licenseFile.trim()
          ? item.licenseFile.trim()
          : null,
      ...(typeof rawEnableTelemetry === "boolean" ? { enableTelemetry: rawEnableTelemetry } : {}),
    });
  }
  return out;
}

/**
 * Fetch raw cartridge bytes for either a static/fixture URL entry or a
 * Launchpad-published cartridge (`POST /try/store/api` with `{ op: "download", id }`).
 *
 * @param {object} entry
 * @param {typeof fetch} [fetchImpl=fetch]
 * @returns {Promise<Uint8Array>}
 */
export async function fetchCartridgeBytes(entry, fetchImpl = fetch) {
  if (!entry || typeof entry !== "object") {
    throw new Error("invalid cartridge entry");
  }
  const url = sanitizeCartridgeRomUrl(entry.url);
  const proxyUrl =
    typeof entry.proxyUrl === "string" &&
    entry.proxyUrl.trim().startsWith("/try/system/rom?id=") &&
    !hasUnsafePathTraversal(entry.proxyUrl.trim())
      ? entry.proxyUrl.trim()
      : null;
  const rawUrl = deriveCommitPinnedRawUrl(entry.rawUrl) || resolveVendoredRawUrl(entry);
  const chip8Url =
    !url && CHIP8_SYSTEMS.has(entry.systemId) ? resolveChip8RomUrl(entry) : null;
  const isPublishedDownload =
    (entry.source === "published" || entry.isPublished === true) &&
    !url &&
    typeof entry.appId === "string" &&
    entry.appId.trim().length > 0;

  const candidates = [];
  if (isPublishedDownload) {
    candidates.push({
      label: `/try/store/api (download ${entry.appId.trim()})`,
      run: () =>
        fetchImpl("/try/store/api", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ op: "download", id: entry.appId.trim() }),
        }),
    });
  }
  if (url) {
    candidates.push({ label: url, run: () => fetchImpl(url) });
  } else if (chip8Url) {
    candidates.push({ label: chip8Url, run: () => fetchImpl(chip8Url) });
  }
  if (proxyUrl) {
    candidates.push({ label: proxyUrl, run: () => fetchImpl(proxyUrl) });
  }
  if (rawUrl) {
    candidates.push({ label: rawUrl, run: () => fetchImpl(rawUrl) });
  }

  if (candidates.length === 0) {
    throw new Error(`no ROM path configured for '${entry.cartridgeId || entry.slug || "cartridge"}'`);
  }

  let lastErr = null;
  for (const candidate of candidates) {
    try {
      const res = await candidate.run();
      if (!res || !res.ok) {
        const status = res?.status ?? 0;
        const err = new Error(`fixture ${candidate.label} returned HTTP ${status}`);
        err.status = status;
        err.sourceLabel = candidate.label;
        lastErr = err;
        continue;
      }
      const bytes = new Uint8Array(await res.arrayBuffer());
      const expectedSha =
        typeof entry.sha256 === "string" && SHA256_RE.test(entry.sha256.trim().toLowerCase())
          ? entry.sha256.trim().toLowerCase()
          : null;
      if (expectedSha) {
        const actualSha = sha256Hex(bytes);
        if (actualSha !== expectedSha) {
          const err = new Error(
            `SHA-256 mismatch for '${entry.cartridgeId || entry.slug || "cartridge"}': expected ${expectedSha.slice(0, 12)}…, got ${actualSha.slice(0, 12)}…`,
          );
          err.code = "sha256_mismatch";
          err.sourceLabel = candidate.label;
          throw err;
        }
      }
      return bytes;
    } catch (err) {
      if (err?.code === "sha256_mismatch") throw err;
      lastErr = err;
    }
  }
  throw lastErr || new Error(`failed to fetch '${entry.cartridgeId || entry.slug || "cartridge"}'`);
}

function hasUnsafePathTraversal(str) {
  if (typeof str !== "string" || !str) return true;
  if (UNSAFE_URL_CONTROL_RE.test(str)) return true;
  if (str.includes("\\") || str.includes("//") || str.includes("..")) return true;
  if (/%2e/i.test(str)) return true;
  let decoded = str;
  for (let i = 0; i < 8 && decoded.includes("%"); i++) {
    try {
      const next = decodeURIComponent(decoded);
      if (next === decoded) break;
      decoded = next;
    } catch {
      return true;
    }
    if (
      UNSAFE_URL_CONTROL_RE.test(decoded) ||
      decoded.includes("\\") ||
      decoded.includes("//") ||
      decoded.includes("..") ||
      /%2e/i.test(decoded)
    ) {
      return true;
    }
  }
  return false;
}

/**
 * Strictly sanitize a same-origin Launchpad store URL (`/try/store/...`),
 * falling back to `/try/store/?id=<fallbackAppId>` when unsafe or non-matching.
 */
export function sanitizeSameOriginAppUrl(rawUrl, fallbackAppId = null) {
  const fallback =
    typeof fallbackAppId === "string" && fallbackAppId.trim()
      ? `/try/store/?id=${encodeURIComponent(fallbackAppId.trim())}`
      : null;
  if (typeof rawUrl !== "string") return fallback;
  if (UNSAFE_URL_CONTROL_RE.test(rawUrl)) return fallback;
  const trimmed = rawUrl.trim();
  if (!trimmed || !trimmed.startsWith("/try/store/") || hasUnsafePathTraversal(trimmed)) {
    return fallback;
  }
  return trimmed;
}

export function sanitizeCartridgeRomUrl(rawRomUrl) {
  if (typeof rawRomUrl !== "string") return null;
  if (UNSAFE_URL_CONTROL_RE.test(rawRomUrl)) return null;
  const trimmedUrl = rawRomUrl.trim();
  if (!trimmedUrl) return null;
  if (trimmedUrl.includes("\\")) return null;
  if (trimmedUrl.startsWith("/") && !trimmedUrl.startsWith("//")) {
    return hasUnsafePathTraversal(trimmedUrl) ? null : trimmedUrl;
  }
  if (!/^https:\/\//i.test(trimmedUrl)) return null;
  try {
    const pathStart = trimmedUrl.indexOf("/", 8);
    if (pathStart >= 0 && hasUnsafePathTraversal(trimmedUrl.slice(pathStart))) {
      return null;
    }
    const parsedRom = new URL(trimmedUrl);
    if (
      parsedRom.protocol === "https:" &&
      !parsedRom.username &&
      !parsedRom.password &&
      !parsedRom.hostname.endsWith(".") &&
      !hasUnsafePathTraversal(parsedRom.pathname)
    ) {
      return parsedRom.href;
    }
  } catch {
    return null;
  }
  return null;
}

/**
 * Strictly sanitize an external source or vendor mirror URL.
 * Requires https:, no credentials or control characters (checked before trim),
 * rejects trailing-dot FQDNs, rejects branch/tag refs (main/master/refs/heads/refs/tags),
 * and requires a commit-anchored 40-hex SHA on github.com / www.github.com / raw.githubusercontent.com.
 */
export function sanitizeCommitPinnedUrl(rawUrl) {
  if (typeof rawUrl !== "string") return null;
  if (UNSAFE_URL_CONTROL_RE.test(rawUrl)) return null;
  const trimmed = rawUrl.trim();
  if (!trimmed) return null;
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:") return null;
  if (parsed.username || parsed.password) return null;
  if (parsed.hostname.endsWith(".")) return null;
  if (BRANCH_OR_TAG_REF_RE.test(parsed.pathname)) return null;
  const host = parsed.hostname.toLowerCase();
  if (
    (host === "github.com" || host === "www.github.com") &&
    /\/(?:blob|tree|raw)\//i.test(parsed.pathname) &&
    !GITHUB_COMMIT_PIN_RE.test(parsed.pathname)
  ) {
    return null;
  }
  if (host === "raw.githubusercontent.com" && !RAW_GITHUB_COMMIT_PIN_RE.test(parsed.pathname)) {
    return null;
  }
  return parsed.href;
}

/**
 * Convert a commit-pinned GitHub blob/raw URL into a commit-pinned
 * `https://raw.githubusercontent.com/<org>/<repo>/<40-hex>/<path>` URL.
 * Rejects branch/tag refs, non-40-hex commits, credentials, and path traversal.
 */
export function deriveCommitPinnedRawUrl(rawUrl) {
  if (typeof rawUrl !== "string") return null;
  if (UNSAFE_URL_CONTROL_RE.test(rawUrl)) return null;
  const trimmed = rawUrl.trim();
  if (!trimmed) return null;
  if (trimmed.includes("\\") || trimmed.includes("?") || trimmed.includes("#")) return null;
  const schemeIdx = trimmed.indexOf("://");
  if (schemeIdx < 0) return null;
  const pathStart = trimmed.indexOf("/", schemeIdx + 3);
  if (pathStart < 0) return null;
  const rawPath = trimmed.slice(pathStart);
  if (hasUnsafePathTraversal(rawPath)) return null;
  const sanitized = sanitizeCommitPinnedUrl(trimmed);
  if (!sanitized) return null;
  let parsed;
  try {
    parsed = new URL(sanitized);
  } catch {
    return null;
  }
  if (parsed.search || parsed.hash || parsed.port) return null;
  if (hasUnsafePathTraversal(parsed.pathname)) return null;
  const host = parsed.hostname.toLowerCase();
  if (host === "raw.githubusercontent.com") {
    const m = /^\/([^/]+)\/([^/]+)\/([0-9a-f]{40})\/(.+)$/.exec(parsed.pathname);
    if (!m) return null;
    return `https://raw.githubusercontent.com/${m[1]}/${m[2]}/${m[3]}/${m[4]}`;
  }
  if (host === "github.com" || host === "www.github.com") {
    const m = /^\/([^/]+)\/([^/]+)\/(?:blob|raw)\/([0-9a-f]{40})\/(.+)$/.exec(parsed.pathname);
    if (!m) return null;
    return `https://raw.githubusercontent.com/${m[1]}/${m[2]}/${m[3]}/${m[4]}`;
  }
  return null;
}

/**
 * Resolve the preferred commit-pinned raw URL for a vendored cartridge entry:
 * uses `vendorUrl` when `mirrored: true` with `upstreamUrl` fallback.
 */
export function resolveVendoredRawUrl(entry) {
  if (!entry || typeof entry !== "object") return null;
  if (entry.mirrored === true) {
    return deriveCommitPinnedRawUrl(entry.vendorUrl) || deriveCommitPinnedRawUrl(entry.upstreamUrl);
  }
  return deriveCommitPinnedRawUrl(entry.upstreamUrl) || deriveCommitPinnedRawUrl(entry.vendorUrl);
}

/**
 * Determine whether a catalog entry can be loaded in `/try/system/`.
 */
export function canLoadCartridgeEntry(entry, systemId = null) {
  if (!entry || typeof entry !== "object") return false;
  if (entry.isRocApp === true && typeof entry.wasmUrl === "string" && entry.wasmUrl.startsWith("/try/")) {
    return true;
  }
  if (Boolean(entry.url) || Boolean(entry.proxyUrl) || Boolean(entry.rawUrl) || Boolean(entry.isPublished)) {
    return true;
  }
  const sysId = entry.systemId || systemId;
  return Boolean(sysId && CHIP8_SYSTEMS.has(sysId) && resolveChip8RomUrl(entry));
}

/**
 * Normalize a single entry from `vendored-cartridges.json` while stripping
 * unsafe or branch-pinned URLs and deriving commit-pinned raw & proxy URLs.
 */
export function normalizeVendoredCartridgeEntry(raw, systemId = null) {
  if (!raw || typeof raw !== "object") return null;
  const entrySystemId =
    typeof raw.systemId === "string" && raw.systemId.trim()
      ? raw.systemId.trim().toLowerCase()
      : null;
  if (systemId && entrySystemId && entrySystemId !== systemId.toLowerCase()) {
    return null;
  }
  const cartridgeId =
    typeof raw.cartridgeId === "string" && raw.cartridgeId.trim()
      ? raw.cartridgeId.trim()
      : null;
  const rawSlug =
    typeof raw.slug === "string" && raw.slug.trim()
      ? raw.slug.trim()
      : cartridgeId
        ? extractCartridgeSlug(cartridgeId)
        : sanitizeLocalFilenameToSlug(raw.relPath || raw.title || "cart");
  const key = cartridgeId || (entrySystemId ? `${entrySystemId}/${rawSlug}` : rawSlug);
  if (!key) return null;
  const sha =
    typeof raw.sha256 === "string" && SHA256_RE.test(raw.sha256.trim().toLowerCase())
      ? raw.sha256.trim().toLowerCase()
      : null;
  const safeSameOriginUrl =
    typeof raw.url === "string" &&
    raw.url.startsWith("/try/") &&
    !hasUnsafePathTraversal(raw.url)
      ? raw.url
      : null;
  const mirrored = raw.mirrored === true;
  const upstreamUrl = sanitizeCommitPinnedUrl(raw.upstreamUrl);
  const vendorUrl = sanitizeCommitPinnedUrl(raw.vendorUrl);
  const licenseUrl = sanitizeCommitPinnedUrl(raw.licenseUrl);
  const licenseFile =
    typeof raw.licenseFile === "string" && raw.licenseFile.trim() ? raw.licenseFile.trim() : null;
  const rawUrl = resolveVendoredRawUrl({ mirrored, vendorUrl, upstreamUrl });
  const proxyUrl = rawUrl ? `/try/system/rom?id=${encodeURIComponent(key)}` : null;
  const rawEnableTelemetry =
    typeof raw.enableTelemetry === "boolean"
      ? raw.enableTelemetry
      : raw.quirks?.idTelemetryV1 === true
        ? true
        : undefined;
  return {
    cartridgeId: key,
    systemId: entrySystemId || systemId || null,
    ...(raw.profileId !== undefined ? { profileId: raw.profileId } : {}),
    slug: rawSlug,
    title: typeof raw.title === "string" && raw.title.trim() ? raw.title.trim() : rawSlug,
    author: typeof raw.author === "string" && raw.author.trim() ? raw.author.trim() : null,
    spdx: typeof raw.spdx === "string" && raw.spdx.trim() ? raw.spdx.trim() : null,
    licenseFile,
    licenseUrl,
    sha256: sha,
    sourceId: typeof raw.sourceId === "string" && raw.sourceId.trim() ? raw.sourceId.trim() : null,
    relPath: typeof raw.relPath === "string" && raw.relPath.trim() ? raw.relPath.trim() : null,
    ext: typeof raw.ext === "string" && raw.ext.trim() ? raw.ext.trim() : null,
    mirrored,
    upstreamUrl,
    vendorUrl,
    rawUrl,
    proxyUrl,
    url: safeSameOriginUrl,
    isVendored: true,
    isPublished: false,
    source: "vendored",
    ...(typeof rawEnableTelemetry === "boolean" ? { enableTelemetry: rawEnableTelemetry } : {}),
  };
}

/**
 * Normalize a packaged Roc/WebWasmApp entry from `/try/player/catalog.json`
 * (optionally enriched with `/try/store/api` metadata).
 */
export function normalizeRocAppEntry(raw, storeMeta = null) {
  if (!raw || typeof raw !== "object") return null;
  const id = typeof raw.id === "string" && APP_ID_QUERY_RE.test(raw.id.trim()) ? raw.id.trim() : null;
  if (!id || raw.service) return null;
  const rawSha = raw.wasmSha256 || raw.sha256 || storeMeta?.wasmSha256 || null;
  const safeSha =
    typeof rawSha === "string" && SHA256_RE.test(rawSha.trim().toLowerCase())
      ? rawSha.trim().toLowerCase()
      : null;
  const tags = Array.isArray(raw.tags)
    ? raw.tags
    : Array.isArray(storeMeta?.tags)
      ? storeMeta.tags
      : [];
  return {
    isRocApp: true,
    isPublished: false,
    isVendored: false,
    source: "roc-app",
    appId: id,
    cartridgeId: `roc/${id}`,
    systemId: "roc",
    slug: id,
    title:
      (typeof raw.title === "string" && raw.title.trim()) ||
      (typeof raw.name === "string" && raw.name.trim()) ||
      (typeof storeMeta?.title === "string" && storeMeta.title.trim()) ||
      id,
    author: raw.author || storeMeta?.author || "developing.today",
    description: raw.description || storeMeta?.description || "",
    category: raw.category || storeMeta?.category || "app",
    tags,
    spdx: raw.spdx || raw.license || storeMeta?.spdx || storeMeta?.license || "MIT OR Apache-2.0",
    licenseUrl: sanitizeCommitPinnedUrl(raw.licenseUrl || storeMeta?.licenseUrl),
    sourceUrl: sanitizeCommitPinnedUrl(raw.sourceUrl || storeMeta?.sourceUrl),
    copyright:
      (typeof raw.copyright === "string" && raw.copyright.trim()) ||
      (typeof storeMeta?.copyright === "string" && storeMeta.copyright.trim()) ||
      null,
    sha256: safeSha,
    wasmUrl: `/try/player/apps/${encodeURIComponent(id)}-web.wasm`,
    playerUrl: `/try/player/?app=${encodeURIComponent(id)}`,
    appUrl: `/try/store/?id=${encodeURIComponent(id)}`,
  };
}

/**
 * Fetch all packaged Roc/WebWasmApp apps from `/try/player/catalog.json`
 * and enrich with `/try/store/api` metadata when available.
 */
export async function fetchRocAppsCatalog(fetchImpl = fetch) {
  const load = async () => {
    try {
      const [catResp, storeResp] = await Promise.all([
        fetchImpl("/try/player/catalog.json").catch(() => null),
        fetchImpl("/try/store/api").catch(() => null),
      ]);
      if (!catResp || !catResp.ok) {
        try {
          await storeResp?.body?.cancel?.();
        } catch {
          // ignore body cancel error
        }
        return [];
      }
      const rawCatalog = await catResp.json();
      const list = Array.isArray(rawCatalog) ? rawCatalog : [];
      const storeById = new Map();
      if (storeResp && storeResp.ok) {
        const storeJson = await storeResp.json().catch(() => null);
        const listings = Array.isArray(storeJson?.listings)
          ? storeJson.listings
          : Array.isArray(storeJson)
            ? storeJson
            : [];
        for (const item of listings) {
          if (item && typeof item.id === "string") {
            storeById.set(item.id, item);
          }
        }
      }
      const out = [];
      for (const item of list) {
        const norm = normalizeRocAppEntry(item, storeById.get(item?.id) || null);
        if (norm) out.push(norm);
      }
      return out;
    } catch {
      return [];
    }
  };
  if (fetchImpl === fetch) {
    if (!rocAppsPromise) rocAppsPromise = load();
    return rocAppsPromise;
  }
  return load();
}

/**
 * Filter the unified catalog across scopes (`all`, `current`, `roc`, `cartridges`, `published`)
 * with live cross-system search.
 */
export function filterUnifiedCatalog({
  scope = "current",
  systemId = null,
  builtIn = [],
  published = [],
  vendored = [],
  vendoredAll = [],
  rocApps = [],
  publishedAll = [],
  query = "",
} = {}) {
  const normalizedScope = ["all", "current", "roc", "cartridges", "published"].includes(scope)
    ? scope
    : "current";
  const q = typeof query === "string" ? query.trim().toLowerCase() : "";

  let pool = [];
  if (normalizedScope === "current") {
    pool = mergeAndFilterCartridges({ builtIn, published, vendored, query: "" });
    if (CHIP8_SYSTEMS.has(systemId)) {
      pool = pool.filter((entry) => matchesChip8Profile(entry, systemId));
    }
  } else if (normalizedScope === "roc") {
    pool = Array.isArray(rocApps) ? [...rocApps] : [];
  } else if (normalizedScope === "published") {
    const pubSource =
      Array.isArray(publishedAll) && publishedAll.length > 0 ? publishedAll : published;
    pool = Array.isArray(pubSource) ? [...pubSource] : [];
  } else if (normalizedScope === "cartridges") {
    const allV = Array.isArray(vendoredAll) && vendoredAll.length > 0 ? vendoredAll : vendored;
    const allP = Array.isArray(publishedAll) && publishedAll.length > 0 ? publishedAll : published;
    pool = mergeAndFilterCartridges({ builtIn, published: allP, vendored: allV, query: "" });
  } else {
    // "all": current built-ins + all published + all vendored + all Roc apps
    const allV = Array.isArray(vendoredAll) && vendoredAll.length > 0 ? vendoredAll : vendored;
    const allP = Array.isArray(publishedAll) && publishedAll.length > 0 ? publishedAll : published;
    const carts = mergeAndFilterCartridges({ builtIn, published: allP, vendored: allV, query: "" });
    const rocs = Array.isArray(rocApps) ? rocApps : [];
    pool = [...rocs, ...carts];
  }

  if (!q) return pool;
  return pool.filter((entry) => {
    if (!entry || typeof entry !== "object") return false;
    const haystack = [
      entry.title,
      entry.cartridgeId,
      entry.slug,
      entry.systemId,
      entry.author,
      entry.creator,
      entry.profileId,
      entry.description,
      entry.category,
      entry.appId,
      entry.spdx,
      ...(Array.isArray(entry.tags) ? entry.tags : []),
    ]
      .filter((v) => typeof v === "string" && v)
      .join(" ")
      .toLowerCase();
    return haystack.includes(q);
  });
}

/**
 * Paginate catalog items with a growing window (`limit`), returning visible slice and remaining count.
 */
export function paginateCatalogItems(items, limit = CATALOG_PAGE_SIZE) {
  const list = Array.isArray(items) ? items : [];
  const cap = Number.isInteger(limit) && limit > 0 ? limit : CATALOG_PAGE_SIZE;
  const visible = list.slice(0, cap);
  return {
    visible,
    total: list.length,
    shown: visible.length,
    remaining: Math.max(0, list.length - visible.length),
    hasMore: visible.length < list.length,
  };
}

/**
 * Embedded Roc/WebWasmApp adapter allowing any packaged Roc app to run inside
 * `/try/system/` with pause/resume/step-tick/memory-inspect/poke hooks.
 */
export function createRocAppAdapter({ appEntry, WebWasmAppClass }) {
  let app = null;
  let paused = false;
  let tickCount = 0;
  let lastViewRaw = "";
  let loadedDigest = null;

  const rocKeyFor = (key) => {
    if (key === "ArrowUp") return "\x1b[A";
    if (key === "ArrowDown") return "\x1b[B";
    if (key === "ArrowRight") return "\x1b[C";
    if (key === "ArrowLeft") return "\x1b[D";
    if (key === "Enter") return "\r";
    if (key === "Escape") return "\x1b";
    if (key === "Backspace") return "\x7f";
    if (typeof key === "string" && key.length === 1) return key;
    return "";
  };

  function refreshView() {
    if (!app) {
      lastViewRaw = "";
      return;
    }
    try {
      lastViewRaw = typeof app.layout === "function" ? app.layout(80, 24) : app.view();
    } catch {
      try {
        lastViewRaw = app.view();
      } catch {
        lastViewRaw = "";
      }
    }
  }

  function formatReadableView(raw) {
    if (!raw || typeof raw !== "string") return "";
    if (!raw.startsWith("{")) return raw;
    try {
      const doc = JSON.parse(raw);
      if (doc?.kind === "screen" && Array.isArray(doc.rows)) {
        return doc.rows.join("\n");
      }
      if (doc?.kind === "text" && Array.isArray(doc.lines)) {
        return doc.lines.join("\n");
      }
      if (typeof doc?.title === "string" || Array.isArray(doc?.items) || Array.isArray(doc?.blocks)) {
        return JSON.stringify(doc, null, 2);
      }
    } catch {
      // fall through
    }
    return raw;
  }

  return {
    describe() {
      return {
        systemId: "roc",
        profileId: "roc-web-wasm",
        displayName: appEntry?.title || "Roc App",
      };
    },
    validate(bytes) {
      if (!(bytes instanceof Uint8Array) || bytes.byteLength < 8) {
        return { ok: false, code: "invalid_wasm", reason: "Empty or truncated WASM module" };
      }
      if (bytes[0] !== 0x00 || bytes[1] !== 0x61 || bytes[2] !== 0x73 || bytes[3] !== 0x6d) {
        return { ok: false, code: "invalid_wasm", reason: "Missing WASM magic header" };
      }
      return { ok: true, digest: sha256Hex(bytes) };
    },
    async load(bytes) {
      const val = this.validate(bytes);
      if (!val.ok) return val;
      if (!WebWasmAppClass || typeof WebWasmAppClass.instantiate !== "function") {
        return { ok: false, code: "runtime_unavailable", reason: "WebWasmApp runtime unavailable" };
      }
      app = await WebWasmAppClass.instantiate(bytes, 1n, { buildSha256: val.digest });
      loadedDigest = val.digest;
      paused = false;
      tickCount = 0;
      refreshView();
      return { ok: true, digest: loadedDigest };
    },
    runFrame(opts = {}) {
      if (!app) return { ok: false, code: "not_loaded", reason: "Roc app not loaded" };
      if (paused && opts?.force !== true) {
        return { ok: true, paused: true, frameCount: tickCount };
      }
      try {
        app.sendHostEvent({ kind: "tick", dtMs: 100 });
      } catch {
        // Some Roc apps only respond to key input; keep view fresh.
      }
      tickCount += 1;
      refreshView();
      return { ok: true, frameCount: tickCount };
    },
    step() {
      if (!app) return { ok: false, code: "not_loaded", reason: "Roc app not loaded" };
      const wasPaused = paused;
      paused = false;
      const res = this.runFrame({ force: true });
      paused = wasPaused;
      return res;
    },
    pause() {
      paused = true;
      return { ok: true, paused: true };
    },
    resume() {
      paused = false;
      return { ok: true, paused: false };
    },
    keyDown(key) {
      if (!app) return { ok: false, code: "not_loaded" };
      const encoded = rocKeyFor(key);
      if (!encoded) return { ok: false, code: "unmapped_key" };
      try {
        app.update(1, encoded);
        tickCount += 1;
        refreshView();
        return { ok: true };
      } catch (err) {
        return { ok: false, code: "update_failed", reason: err instanceof Error ? err.message : "error" };
      }
    },
    keyUp() {
      return { ok: true };
    },
    sendText(cmd) {
      if (!app) return { ok: false, code: "not_loaded" };
      try {
        app.update(1, `${cmd}\r`);
        tickCount += 1;
        refreshView();
        return { ok: true };
      } catch (err) {
        return { ok: false, code: "update_failed", reason: err instanceof Error ? err.message : "error" };
      }
    },
    getFrame() {
      if (!lastViewRaw) return { width: 0, height: 0, text: "" };
      if (lastViewRaw.startsWith("{")) {
        try {
          const doc = JSON.parse(lastViewRaw);
          if (doc?.kind === "screen" && Array.isArray(doc.rows)) {
            return {
              format: "screen-json-v1",
              width: doc.width || 80,
              height: doc.height || doc.rows.length,
              view: doc,
              text: doc.rows.join("\n"),
            };
          }
        } catch {
          // ignore
        }
      }
      return { width: 0, height: 0, text: formatReadableView(lastViewRaw) };
    },
    getTextOutput() {
      return formatReadableView(lastViewRaw);
    },
    getDebugState() {
      const memLen = app?.ex?.memory?.buffer?.byteLength || 0;
      return {
        pc: tickCount,
        sp: 0,
        paused,
        flags: paused ? "PAUSED" : "RUNNING",
        cycleCount: tickCount,
        frameCount: tickCount,
        registers: {
          Model: app ? app.model : 0,
          ABI: app ? app.abiVersion() : 0,
          Ticks: tickCount,
        },
        memorySize: memLen,
        regions: memLen > 0 ? [{ name: "WASM Linear Memory", offset: 0, size: memLen }] : [],
      };
    },
    readMemory(offset, length) {
      const buf = app?.ex?.memory?.buffer;
      if (!buf) return new Uint8Array(0);
      const start = Math.max(0, Math.min(buf.byteLength, Math.trunc(offset) || 0));
      const len = Math.max(0, Math.min(buf.byteLength - start, Math.trunc(length) || 0));
      return new Uint8Array(buf, start, len).slice();
    },
    writeMemory(offset, byte) {
      const buf = app?.ex?.memory?.buffer;
      if (!buf) return { ok: false, readOnly: true, reason: "No WASM memory" };
      if (typeof offset !== "number" || !Number.isFinite(offset)) {
        return { ok: false, reason: "Invalid memory address" };
      }
      if (typeof byte !== "number" || !Number.isFinite(byte)) {
        return { ok: false, reason: "Invalid byte value" };
      }
      const addr = Math.trunc(offset);
      if (addr < 0 || addr >= buf.byteLength) {
        return { ok: false, reason: "Address out of WASM linear memory bounds" };
      }
      new Uint8Array(buf)[addr] = byte & 0xff;
      return { ok: true };
    },
    resetSameRom() {
      if (!app) return { ok: false, code: "not_loaded" };
      app.reset(1n);
      tickCount = 0;
      refreshView();
      return { ok: true };
    },
    snapshot() {
      if (!app) return { ok: false, code: "not_loaded" };
      const text = app.snapshot();
      return {
        ok: true,
        envelope: {
          schema: "id.vm-save/v1",
          systemId: "roc",
          profileId: "roc-web-wasm",
          sha256: loadedDigest || "0".repeat(64),
          stateText: text,
        },
      };
    },
    restore(envelope) {
      if (!app || typeof envelope?.stateText !== "string") {
        return { ok: false, code: "invalid_snapshot" };
      }
      app.restore(envelope.stateText);
      refreshView();
      return { ok: true };
    },
    getDiagnostics() {
      return {
        systemId: "roc",
        profileId: "roc-web-wasm",
        runtimeId: "roc-web-wasm-v1",
        guestHash: loadedDigest,
      };
    },
    eject() {
      app = null;
      lastViewRaw = "";
      paused = false;
      tickCount = 0;
    },
    dispose() {
      this.eject();
    },
  };
}

/**
 * Step exactly 1 frame on ANY of the 25 VM adapters (or Roc app adapter),
 * even while paused (temporarily resumes `gb`/`gbc`/`chip8` adapters that skip
 * `runFrame()` when paused, then immediately re-pauses).
 */
export function stepSingleFrame(adapter) {
  if (!adapter || typeof adapter.runFrame !== "function") {
    return { ok: false, code: "no_adapter", reason: "No active adapter." };
  }
  let wasPaused = false;
  try {
    const dbg = typeof adapter.getDebugState === "function" ? adapter.getDebugState() : null;
    wasPaused =
      dbg?.paused === true ||
      dbg?.flags?.paused === true ||
      (typeof adapter.isPaused === "function" && adapter.isPaused() === true);
  } catch {
    wasPaused = false;
  }

  if (wasPaused && typeof adapter.resume === "function") {
    adapter.resume();
    const res = adapter.runFrame({ force: true });
    if (typeof adapter.pause === "function") adapter.pause();
    return res;
  }

  let res = adapter.runFrame({ force: true });
  if (res && (res.paused === true || res.skipped === true) && typeof adapter.resume === "function") {
    adapter.resume();
    res = adapter.runFrame({ force: true });
    if (typeof adapter.pause === "function") adapter.pause();
  }
  return res;
}

/**
 * Step 1 CPU instruction on `instruction`-mode VMs; returns `frame_only` on frame-only VMs.
 */
export function stepSingleInstruction(adapter, sys) {
  if (!adapter) {
    return { ok: false, code: "no_adapter", reason: "No active adapter." };
  }
  if (sys?.capabilities?.stepMode !== "instruction" || typeof adapter.step !== "function") {
    return {
      ok: false,
      code: "frame_only",
      reason: "Instruction stepping is only supported on instruction-mode VMs.",
    };
  }
  return adapter.step(1);
}

/**
 * Execute one frame tick during Run. When active PC breakpoints exist on an
 * instruction-mode VM, steps in bounded instruction batches checking `pc`
 * after each instruction so breakpoints halt mid-frame on the exact PC.
 */
export function runFrameWithBreakpoints(adapter, sys, controller, maxStepsPerFrame = 512) {
  if (!adapter) return { res: null, bpHit: { hit: false, pc: null } };
  const hasBps = Boolean(controller && controller.breakpoints.list().length > 0);
  if (
    hasBps &&
    sys?.capabilities?.stepMode === "instruction" &&
    typeof adapter.step === "function"
  ) {
    const isChip8 = CHIP8_SYSTEMS.has(sys?.systemId);
    const tickrate = isChip8 ? adapter.getRecords?.()?.tickrate : null;
    const budget = Number.isInteger(tickrate) && tickrate > 0
      ? Math.min(tickrate, 1000)
      : Math.max(1, Math.min(4096, Math.trunc(maxStepsPerFrame) || 512));
    let lastRes = { ok: true };
    for (let i = 0; i < budget; i += 1) {
      lastRes = adapter.step(1);
      if (lastRes && (lastRes.ok === false || lastRes.halted === true || lastRes.records?.halted === true)) {
        return { res: lastRes, bpHit: { hit: false, pc: null } };
      }
      const bpHit = controller.checkBreakpointHit(adapter);
      if (bpHit.hit) {
        return { res: lastRes, bpHit };
      }
    }
    // A breakpoint interrupts the frame before its timer edge.
    if (isChip8 && typeof adapter.tickTimer === "function") lastRes = adapter.tickTimer(1);
    return { res: lastRes, bpHit: { hit: false, pc: null } };
  }

  const res = typeof adapter.runFrame === "function" ? adapter.runFrame() : { ok: true };
  const bpHit = controller ? controller.checkBreakpointHit(adapter) : { hit: false, pc: null };
  return { res, bpHit };
}

/**
 * Handle debugger keyboard shortcuts (`P`/`F8` Pause/Resume, `F10` Step Frame, `F11` Step Instr)
 * when focus is outside editable inputs.
 */
export function handleDebuggerShortcut(ev, actions = {}) {
  if (!ev || typeof ev !== "object") return false;
  if (ev.ctrlKey || ev.metaKey || ev.altKey) return false;
  if (isEditableTarget(ev.target)) return false;
  const key = typeof ev.key === "string" ? ev.key : "";
  if (key === "F8" || key === "p" || key === "P") {
    ev.preventDefault?.();
    actions.onTogglePause?.();
    return true;
  }
  if (key === "F10") {
    ev.preventDefault?.();
    actions.onStepFrame?.();
    return true;
  }
  if (key === "F11") {
    ev.preventDefault?.();
    actions.onStepInstr?.();
    return true;
  }
  return false;
}

/**
 * Fetch and normalize vendored cartridges from `/try/src/vendored-cartridges.json`.
 */
export async function fetchVendoredCartridges(systemId = null, fetchImpl = fetch) {
  const loadAll = async () => {
    try {
      const resp = await fetchImpl("/try/src/vendored-cartridges.json");
      if (!resp || !resp.ok) return [];
      const doc = await resp.json();
      const list = Array.isArray(doc)
        ? doc
        : Array.isArray(doc?.cartridges)
          ? doc.cartridges
          : [];
      const out = [];
      for (const item of list) {
        const norm = normalizeVendoredCartridgeEntry(item, null);
        if (norm) out.push(norm);
      }
      return out;
    } catch {
      return [];
    }
  };

  let all;
  if (fetchImpl === fetch) {
    if (!vendoredCartsPromise) {
      vendoredCartsPromise = loadAll();
    }
    all = await vendoredCartsPromise;
  } else {
    all = await loadAll();
  }
  if (!systemId) return all;
  const target = String(systemId).trim().toLowerCase();
  return all.filter((entry) => !entry.systemId || entry.systemId === target);
}

/**
 * Determine whether a DOM event target is an editable text/form control.
 */
export function isEditableTarget(target) {
  if (!target || typeof target !== "object") return false;
  const tag = typeof target.tagName === "string" ? target.tagName.toUpperCase() : "";
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  if (target.isContentEditable === true) return true;
  if (typeof target.getAttribute === "function") {
    const ce = target.getAttribute("contenteditable");
    if (ce === "" || ce === "true") return true;
  }
  return false;
}

/**
 * Map a browser KeyboardEvent to the active VM adapter's key identifier.
 */
export function mapKeyboardEventToAdapterKey(ev, systemId) {
  if (!ev || typeof ev !== "object") return null;
  const rawKey = typeof ev.key === "string" ? ev.key : "";
  if (CHIP8_SYSTEMS.has(systemId)) {
    if (CHIP8_KEY_MAP[rawKey]) return CHIP8_KEY_MAP[rawKey];
    const lower = rawKey.toLowerCase();
    if (CHIP8_KEY_MAP[lower]) return CHIP8_KEY_MAP[lower];
    return null;
  }
  return rawKey || (typeof ev.code === "string" ? ev.code : null);
}

/**
 * Merge built-in, published, and vendored cartridges, deduplicating by
 * `cartridgeId`, sanitizing source/vendor URLs, and filtering by live search query.
 */
export function mergeAndFilterCartridges({
  builtIn = [],
  published = [],
  vendored = [],
  query = "",
} = {}) {
  const byId = new Map();
  const order = [];

  for (const entry of Array.isArray(builtIn) ? builtIn : []) {
    if (!entry || typeof entry !== "object") continue;
    const key = entry.cartridgeId || entry.slug;
    if (!key) continue;
    const normalized = {
      ...entry,
      ...(entry.url !== undefined ? { url: sanitizeCartridgeRomUrl(entry.url) } : {}),
      upstreamUrl: sanitizeCommitPinnedUrl(entry.upstreamUrl),
      vendorUrl: sanitizeCommitPinnedUrl(entry.vendorUrl),
      licenseUrl: sanitizeCommitPinnedUrl(entry.licenseUrl),
      ...(entry.appUrl !== undefined || entry.appId
        ? { appUrl: sanitizeSameOriginAppUrl(entry.appUrl, entry.appId || null) }
        : {}),
      isPublished: Boolean(entry.isPublished),
      isVendored: Boolean(entry.isVendored),
    };
    if (!byId.has(key)) {
      byId.set(key, normalized);
      order.push(key);
    }
  }

  for (const entry of Array.isArray(published) ? published : []) {
    if (!entry || typeof entry !== "object") continue;
    const key = entry.cartridgeId || entry.slug;
    if (!key) continue;
    const safeUrl = sanitizeCartridgeRomUrl(entry.url);
    const safeUpstream = sanitizeCommitPinnedUrl(entry.upstreamUrl);
    const safeVendor = sanitizeCommitPinnedUrl(entry.vendorUrl);
    const safeLicenseUrl = sanitizeCommitPinnedUrl(entry.licenseUrl);
    if (byId.has(key)) {
      const prev = byId.get(key);
      const resolvedAppId = entry.appId || prev.appId || null;
      const mergedTelemetry =
        typeof entry.enableTelemetry === "boolean"
          ? entry.enableTelemetry
          : typeof prev.enableTelemetry === "boolean"
            ? prev.enableTelemetry
            : undefined;
      byId.set(key, {
        ...prev,
        ...entry,
        url: safeUrl || prev.url || null,
        sha256: entry.sha256 || prev.sha256 || null,
        upstreamUrl: safeUpstream || prev.upstreamUrl || null,
        vendorUrl: safeVendor || prev.vendorUrl || null,
        licenseUrl: safeLicenseUrl || prev.licenseUrl || null,
        licenseFile: entry.licenseFile || prev.licenseFile || null,
        isPublished: true,
        appId: resolvedAppId,
        appUrl: sanitizeSameOriginAppUrl(entry.appUrl ?? prev.appUrl, resolvedAppId),
        ...(typeof mergedTelemetry === "boolean" ? { enableTelemetry: mergedTelemetry } : {}),
      });
    } else {
      const resolvedAppId = entry.appId || null;
      byId.set(key, {
        ...entry,
        url: safeUrl,
        upstreamUrl: safeUpstream,
        vendorUrl: safeVendor,
        licenseUrl: safeLicenseUrl,
        appId: resolvedAppId,
        appUrl: sanitizeSameOriginAppUrl(entry.appUrl, resolvedAppId),
        isPublished: true,
      });
      order.push(key);
    }
  }

  for (const rawEntry of Array.isArray(vendored) ? vendored : []) {
    const norm = normalizeVendoredCartridgeEntry(rawEntry, null);
    if (!norm) continue;
    const key = norm.cartridgeId || norm.slug;
    if (!key) continue;
    if (byId.has(key)) {
      const prev = byId.get(key);
      const mergedTelemetry =
        typeof prev.enableTelemetry === "boolean"
          ? prev.enableTelemetry
          : typeof norm.enableTelemetry === "boolean"
            ? norm.enableTelemetry
            : undefined;
      byId.set(key, {
        ...prev,
        isVendored: true,
        upstreamUrl: prev.upstreamUrl || norm.upstreamUrl || null,
        vendorUrl: prev.vendorUrl || norm.vendorUrl || null,
        licenseUrl: prev.licenseUrl || norm.licenseUrl || null,
        licenseFile: prev.licenseFile || norm.licenseFile || null,
        author: prev.author || norm.author || null,
        spdx: prev.spdx || norm.spdx || null,
        sha256: prev.sha256 || norm.sha256 || null,
        sourceId: prev.sourceId || norm.sourceId || null,
        relPath: prev.relPath || norm.relPath || null,
        ...(typeof mergedTelemetry === "boolean" ? { enableTelemetry: mergedTelemetry } : {}),
      });
    } else {
      byId.set(key, norm);
      order.push(key);
    }
  }

  const merged = order.map((k) => byId.get(k));
  const needle = typeof query === "string" ? query.trim().toLowerCase() : "";
  if (!needle) return merged;

  return merged.filter((entry) => {
    const haystack = [
      entry.title,
      entry.cartridgeId,
      entry.slug,
      entry.author,
      entry.description,
      entry.spdx,
      entry.appId,
      entry.sourceId,
      entry.systemId,
      entry.relPath,
    ]
      .filter((v) => typeof v === "string" && v.length > 0)
      .join(" ")
      .toLowerCase();
    return haystack.includes(needle);
  });
}

/**
 * Defensively load `../platforms/first-load-notice.mjs` (owned by M2) and show
 * the website banner toast unless hidden by user preference. Never throws if
 * `first-load-notice.mjs` is absent.
 */
export async function maybeShowFirstLoadNotice(opts) {
  const {
    container,
    sys,
    cartEntry,
    onOpenNotices,
    loadNoticeModule = () => import("../platforms/first-load-notice.mjs"),
    storage,
  } = opts || {};
  let mod = null;
  try {
    mod = await loadNoticeModule();
  } catch {
    return { shown: false, reason: "module_unavailable" };
  }
  if (!mod || typeof mod.showWebNoticeToast !== "function") {
    return { shown: false, reason: "module_unavailable" };
  }
  try {
    if (typeof mod.isFirstLoadNoticeHidden === "function" && mod.isFirstLoadNoticeHidden(storage)) {
      if (activeFirstLoadNoticeHandle && typeof activeFirstLoadNoticeHandle.dismiss === "function") {
        try {
          activeFirstLoadNoticeHandle.dismiss();
        } catch {
          // ignore prior toast dismiss error
        }
        activeFirstLoadNoticeHandle = null;
      }
      return { shown: false, reason: "hidden_by_user" };
    }
    if (activeFirstLoadNoticeHandle && typeof activeFirstLoadNoticeHandle.dismiss === "function") {
      try {
        activeFirstLoadNoticeHandle.dismiss();
      } catch {
        // ignore prior toast dismiss error
      }
      activeFirstLoadNoticeHandle = null;
    }
    const copyright =
      cartEntry?.copyright ||
      (cartEntry?.author
        ? `Copyright ${cartEntry.author}`
        : "Copyright developing.today LLC & contributors to the project.");
    const handle = mod.showWebNoticeToast({
      container,
      title: cartEntry?.title || sys?.displayName || "Cartridge Machine Console",
      license: cartEntry?.spdx || sys?.license?.spdx || "MIT OR Apache-2.0",
      licenseUrl: cartEntry?.licenseUrl || sys?.license?.licenseUrl || null,
      author: cartEntry?.author || "developing.today LLC & contributors",
      copyright,
      sourceUrl: cartEntry?.upstreamUrl || cartEntry?.sourceUrl || sys?.license?.upstreamUrl || null,
      vendorUrl: cartEntry?.vendorUrl || sys?.license?.vendorUrl || null,
      autoDismissMs: 3500,
      onOpenNotices,
      storage,
    });
    if (handle && typeof handle.dismiss === "function") {
      activeFirstLoadNoticeHandle = handle;
    }
    return { shown: true, reason: null };
  } catch {
    return { shown: false, reason: "toast_error" };
  }
}

/**
 * Trigger the first-load attribution notice for the currently active system /
 * cartridge / Roc app load, deduplicating identical consecutive loads and
 * dismissing any prior active toast cleanly.
 */
export async function triggerFirstLoadNoticeForCurrentLoad(opts) {
  const { force = false } = opts || {};
  const sysId = activeSystem?.systemId || "";
  const cartId =
    activeCartEntry?.cartridgeId || activeCartEntry?.appId || activeCartEntry?.slug || "";
  const digest = activeCartDigest || activeCartEntry?.sha256 || "";
  const loadKey = `${sysId}|${cartId}|${digest}`;
  if (!sysId && !cartId && !digest) {
    return { shown: false, reason: "no_active_load" };
  }
  if (!force && loadKey === lastNoticedLoadKey) {
    return { shown: false, reason: "duplicate_load" };
  }
  const prevNoticedLoadKey = lastNoticedLoadKey;
  lastNoticedLoadKey = loadKey;
  if (activeFirstLoadNoticeHandle && typeof activeFirstLoadNoticeHandle.dismiss === "function") {
    try {
      activeFirstLoadNoticeHandle.dismiss();
    } catch {
      // ignore prior toast dismiss error
    }
    activeFirstLoadNoticeHandle = null;
  }
  const container = typeof document !== "undefined" ? $("first-load-notice-mount") : null;
  try {
    const res = await maybeShowFirstLoadNotice({
      container,
      sys: activeSystem,
      cartEntry: activeCartEntry,
      onOpenNotices: () => {
        $("notices-mount")?.scrollIntoView?.({ behavior: "smooth", block: "start" });
      },
    });
    if (res && (res.reason === "module_unavailable" || res.reason === "toast_error")) {
      if (lastNoticedLoadKey === loadKey) lastNoticedLoadKey = prevNoticedLoadKey;
    }
    return res;
  } catch (err) {
    if (lastNoticedLoadKey === loadKey) lastNoticedLoadKey = null;
    throw err;
  }
}

/**
 * Read or update `id.hideFirstLoadNotice` preference via `first-load-notice.mjs`
 * when present, falling back to direct `storage` access.
 */
export async function syncFirstLoadNoticePreference({
  checkbox,
  loadNoticeModule = () => import("../platforms/first-load-notice.mjs"),
  storage = typeof localStorage !== "undefined" ? localStorage : null,
} = {}) {
  let mod = null;
  try {
    mod = await loadNoticeModule();
  } catch {
    mod = null;
  }

  const readHidden = () => {
    try {
      if (mod && typeof mod.isFirstLoadNoticeHidden === "function") {
        return Boolean(mod.isFirstLoadNoticeHidden(storage));
      }
      return storage?.getItem?.(FIRST_LOAD_NOTICE_STORAGE_KEY) === "1";
    } catch {
      return false;
    }
  };

  const writeHidden = (hidden) => {
    try {
      if (mod && typeof mod.setFirstLoadNoticeHidden === "function") {
        mod.setFirstLoadNoticeHidden(Boolean(hidden), storage);
        return;
      }
      if (hidden) {
        storage?.setItem?.(FIRST_LOAD_NOTICE_STORAGE_KEY, "1");
      } else {
        storage?.removeItem?.(FIRST_LOAD_NOTICE_STORAGE_KEY);
      }
    } catch {
      // Ignore storage quota or privacy-mode errors.
    }
  };

  if (checkbox) {
    checkbox.checked = !readHidden();
    checkbox.addEventListener("change", () => {
      writeHidden(!checkbox.checked);
    });
  }
  return { hidden: readHidden(), writeHidden };
}

export function verifyShaPrefix(digest, requestedShaPrefix) {
  if (
    requestedShaPrefix === null ||
    requestedShaPrefix === undefined ||
    requestedShaPrefix === ""
  ) {
    return { ok: true };
  }
  if (typeof requestedShaPrefix !== "string") {
    return {
      ok: false,
      reason: "invalid sha256 prefix",
    };
  }
  const prefix = requestedShaPrefix.toLowerCase();
  if (!SHA256_PREFIX_RE.test(prefix)) {
    return {
      ok: false,
      reason: `invalid sha256 prefix '${prefix}'`,
    };
  }
  const normalized = typeof digest === "string" ? digest.toLowerCase() : "";
  if (!SHA256_RE.test(normalized)) {
    return {
      ok: false,
      reason: `cannot verify deep-link sha256 '${prefix}': cartridge digest unavailable`,
    };
  }
  if (!normalized.startsWith(prefix)) {
    return {
      ok: false,
      reason: `deep-link sha256 '${prefix}' does not match cartridge digest`,
    };
  }
  return { ok: true };
}

export function verifyPinnedEntrySha256(entry, validatedDigest, expectedShaPrefix = null) {
  if (!entry || typeof entry !== "object") {
    return {
      ok: false,
      reason: "invalid cartridge metadata",
    };
  }

  let rawCartId;
  let rawSlug;
  let rawPinned;
  try {
    rawCartId = entry.cartridgeId;
    rawSlug = entry.slug;
    rawPinned = entry.sha256;
  } catch {
    return {
      ok: false,
      reason: "invalid cartridge metadata",
    };
  }

  const cartLabel =
    typeof rawCartId === "string" && rawCartId
      ? rawCartId
      : typeof rawSlug === "string" && rawSlug
        ? rawSlug
        : "cartridge";

  let prefix = null;
  if (expectedShaPrefix !== null && expectedShaPrefix !== undefined && expectedShaPrefix !== "") {
    if (typeof expectedShaPrefix !== "string") {
      return {
        ok: false,
        reason: `invalid deep-link sha256 prefix for '${cartLabel}'`,
      };
    }
    const normalizedPrefix = expectedShaPrefix.toLowerCase();
    if (!SHA256_PREFIX_RE.test(normalizedPrefix)) {
      return {
        ok: false,
        reason: `invalid deep-link sha256 prefix for '${cartLabel}'`,
      };
    }
    prefix = normalizedPrefix;
  }

  if (typeof rawPinned !== "string" || !SHA256_RE.test(rawPinned.toLowerCase())) {
    return {
      ok: false,
      reason: `missing or invalid pinned sha256 metadata for '${cartLabel}'`,
    };
  }
  const pinned = rawPinned.toLowerCase();

  const actual =
    typeof validatedDigest === "string" && SHA256_RE.test(validatedDigest.toLowerCase())
      ? validatedDigest.toLowerCase()
      : null;

  if (prefix && !pinned.startsWith(prefix)) {
    return {
      ok: false,
      reason: `deep-link sha256 '${prefix}' does not match '${cartLabel}'`,
    };
  }

  if (!actual) {
    return {
      ok: false,
      reason: `cannot verify pinned sha256 for '${cartLabel}': cartridge digest unavailable`,
    };
  }

  if (actual !== pinned) {
    return {
      ok: false,
      reason: `pinned sha256 mismatch for '${cartLabel}': expected ${pinned.slice(0, 12)}…, got ${actual.slice(0, 12)}…`,
    };
  }

  if (prefix && !actual.startsWith(prefix)) {
    return {
      ok: false,
      reason: `deep-link sha256 '${prefix}' does not match '${cartLabel}'`,
    };
  }

  return { ok: true, digest: actual };
}

export function resolveSaveLookupIdentity({
  adapter,
  activeSystem: sys,
  activeCartDigest: cartDigest,
  activeCartEntry: cartEntry,
}) {
  const desc = adapter && typeof adapter.describe === "function" ? adapter.describe() || {} : {};
  const diag =
    adapter && typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics() || {} : {};
  const systemId = desc.systemId || diag.systemId || sys?.systemId || null;
  const profileId = desc.profileId || diag.profileId || sys?.profileId || null;
  const candidates = [cartDigest, cartEntry?.sha256, diag.guestHash];
  let sha256 = null;
  for (const candidate of candidates) {
    if (typeof candidate === "string") {
      const lower = candidate.toLowerCase();
      if (SHA256_RE.test(lower)) {
        sha256 = lower;
        break;
      }
    }
  }
  return { systemId, profileId, sha256 };
}

export function selectChip8CatalogEntry(allCarts, requestedSlug, maxDisplay = 12) {
  const list = Array.isArray(allCarts) ? allCarts : [];
  const defaultSlice = list.slice(0, maxDisplay);
  if (!requestedSlug) {
    return { matched: list[0] || null, displayedCarts: defaultSlice, notFound: false };
  }
  const idx = list.findIndex((c) => c && extractCartridgeSlug(c.cartridgeId) === requestedSlug);
  if (idx < 0) {
    return { matched: null, displayedCarts: defaultSlice, notFound: true };
  }
  const matched = list[idx];
  const displayedCarts =
    idx < maxDisplay
      ? defaultSlice
      : [matched, ...list.slice(0, Math.max(0, maxDisplay - 1))];
  return { matched, displayedCarts, notFound: false };
}

export function selectStandardCartEntry(cartEntries, requestedSlug) {
  const list = Array.isArray(cartEntries) ? cartEntries : [];
  if (!requestedSlug) {
    return { matched: list[0] || null, notFound: false };
  }
  const matched = list.find((c) => c && c.slug === requestedSlug) || null;
  return { matched, notFound: matched === null };
}

export function resolveChip8RomUrl(entry) {
  if (!entry || typeof entry !== "object") return null;
  if (typeof entry.url === "string" && entry.url.startsWith("/try/platforms/fixtures/chip8/")) {
    return entry.url;
  }
  const quirkFile = entry.quirks && typeof entry.quirks.file === "string" ? entry.quirks.file : null;
  if (quirkFile && CH8_FILENAME_RE.test(quirkFile)) {
    return `/try/platforms/fixtures/chip8/${quirkFile}`;
  }
  if (typeof entry.upstreamUrl === "string") {
    const idx = entry.upstreamUrl.lastIndexOf("/");
    const filename = idx >= 0 ? entry.upstreamUrl.slice(idx + 1) : "";
    if (CH8_FILENAME_RE.test(filename)) {
      return `/try/platforms/fixtures/chip8/roms/${filename}`;
    }
  }
  return null;
}

export function decodeScreenJsonToRgba(frame) {
  if (!frame || frame.format !== "screen-json-v1" || !frame.view) return null;
  let doc = null;
  if (typeof frame.view === "string") {
    try {
      doc = JSON.parse(frame.view);
    } catch {
      return null;
    }
  } else if (typeof frame.view === "object") {
    doc = frame.view;
  }
  if (!doc || !Array.isArray(doc.rows)) return null;
  const rows = doc.rows;
  const width =
    Number.isInteger(doc.width) && doc.width > 0
      ? doc.width
      : Number.isInteger(frame.width) && frame.width > 0
        ? frame.width
        : 0;
  const height =
    Number.isInteger(doc.height) && doc.height > 0
      ? doc.height
      : Number.isInteger(frame.height) && frame.height > 0
        ? frame.height
        : rows.length;
  if (width <= 0 || height <= 0 || width > 1024 || height > 1024) return null;

  const rgba = new Uint8ClampedArray(width * height * 4);
  for (let y = 0; y < height; y += 1) {
    const row = typeof rows[y] === "string" ? rows[y] : "";
    for (let x = 0; x < width; x += 1) {
      const ch = x < row.length ? row.charCodeAt(x) : 32;
      const off = (y * width + x) * 4;
      if (ch === 32) {
        // Dark background (#0b1118)
        rgba[off] = 11;
        rgba[off + 1] = 17;
        rgba[off + 2] = 24;
        rgba[off + 3] = 255;
      } else if (ch === 43) {
        // '+' XO-CHIP plane 2 (bright yellow)
        rgba[off] = 255;
        rgba[off + 1] = 226;
        rgba[off + 2] = 56;
        rgba[off + 3] = 255;
      } else if (ch === 64) {
        // '@' XO-CHIP both planes (bright white)
        rgba[off] = 248;
        rgba[off + 1] = 250;
        rgba[off + 2] = 252;
        rgba[off + 3] = 255;
      } else {
        // '#' plane 1 (phosphor green)
        rgba[off] = 0;
        rgba[off + 1] = 255;
        rgba[off + 2] = 136;
        rgba[off + 3] = 255;
      }
    }
  }
  return { width, height, rgba };
}

function appendFraming(route, framingParams) {
  if (!framingParams || [...framingParams.keys()].length === 0) return route;
  const u = new URL(route, location.origin);
  for (const [k, v] of framingParams.entries()) {
    u.searchParams.set(k, v);
  }
  return u.pathname + u.search;
}

function resolveRouteFromLocation() {
  const { cleanSearch, framingParams, cartSlug, appId, rocAppId } = extractLaunchQueryParams(location.search);
  if (location.pathname === "/try/system/" || location.pathname === "/try/system/index.html") {
    return {
      ok: true,
      value: { kind: "system", systemId: "wasm4", slug: cartSlug, sha256Prefix: null, appId, rocAppId },
      framingParams,
    };
  }
  const parsed = parseConsoleRoute(location.pathname, cleanSearch);
  if (!parsed.ok) {
    return { ok: false, reason: parsed.reason, framingParams };
  }
  return {
    ok: true,
    value: {
      ...parsed.value,
      slug: parsed.value.slug || cartSlug,
      appId,
      rocAppId,
    },
    framingParams,
  };
}

function setStatus(message, mode = "supported") {
  const el = $("console-status");
  if (!el) return;
  el.textContent = message;
  el.setAttribute("data-mode", mode);
}

function budgetClassForSystem(sys) {
  if (!sys) return "60hz";
  if (sys.capabilities?.stepMode === "turn") return "turn";
  if (sys.limits?.targetHz === 30) return "30hz";
  return "60hz";
}

function targetFrameMsForClass(budgetClass) {
  if (budgetClass === "turn") return 250.0;
  if (budgetClass === "30hz") return 33.3;
  return 16.7;
}

const latestSystemTiming = observeHostedTiming();

function renderDiagnostics() {
  renderChip8State();
  const mount = $("diagnostics-mount");
  if (!mount) return;
  const diag = activeAdapter && typeof activeAdapter.getDiagnostics === "function"
    ? activeAdapter.getDiagnostics() || {}
    : {};
  const budgetClass = budgetClassForSystem(activeSystem);
  const snapshot = buildDiagnosticSnapshot({
    buildId: "id-explorer-system-m7",
    runtimeId: diag.runtimeId || activeSystem?.runtimeId || null,
    runtimeVersion: activeSystem?.license?.revision || "v1",
    systemId: activeSystem?.systemId || diag.systemId || null,
    profileId: activeSystem?.profileId || diag.profileId || null,
    guestHash: activeCartDigest || diag.guestHash || activeCartEntry?.sha256 || null,
    fps: lastFrameMs && lastFrameMs > 0 ? Math.min(activeSystem?.limits?.targetHz || 60, 1000 / lastFrameMs) : null,
    budgetClass,
    targetFrameMs: targetFrameMsForClass(budgetClass),
    frameMs: lastFrameMs,
    frameBudgetMisses: Number.isInteger(diag.budgetMisses) ? diag.budgetMisses : 0,
    guestMs: lastGuestMs,
    abiMs: 0,
    renderMs: lastRenderMs,
    memBytes: Number.isInteger(diag.memBytes) ? diag.memBytes : null,
    memLimitBytes: activeSystem?.limits?.maxMemoryBytes ?? null,
    fuelUsed: Number.isInteger(diag.fuelUsed) ? diag.fuelUsed : null,
    fuelLimit: activeSystem?.limits?.maxFuelPerFrame ?? null,
    fuelRefused: false,
    audioUnderruns: Math.max(
      Number.isInteger(diag.audioUnderruns) ? diag.audioUnderruns : 0,
      vmAudio.getState().audioUnderruns,
    ),
    coldLaunchMs: lastColdLaunchMs,
    saveMs: lastSaveMs,
    supportMode,
    degradedReason,
    remotePhases: latestSystemTiming(),
  });
  mount.replaceChildren(renderDiagnosticsDom(snapshot, document));
}

function renderFrameToDom() {
  const canvas = $("vm-screen");
  const textEl = $("vm-text");
  if (!canvas || !textEl) return;

  const t0 = performance.now();
  const frame = activeAdapter && typeof activeAdapter.getFrame === "function"
    ? activeAdapter.getFrame()
    : null;

  let renderedFramebuffer = false;
  if (frame && frame.rgba && ArrayBuffer.isView(frame.rgba) && frame.width > 0 && frame.height > 0) {
    canvas.hidden = false;
    if (canvas.width !== frame.width) canvas.width = frame.width;
    if (canvas.height !== frame.height) canvas.height = frame.height;
    const ctx = canvas.getContext("2d");
    if (ctx) {
      const clamped = new Uint8ClampedArray(
        frame.rgba.buffer,
        frame.rgba.byteOffset,
        frame.rgba.byteLength,
      );
      if (clamped.byteLength === frame.width * frame.height * 4) {
        const img = new ImageData(clamped, frame.width, frame.height);
        ctx.putImageData(img, 0, 0);
        renderedFramebuffer = true;
      }
    }
  } else {
    const decoded = decodeScreenJsonToRgba(frame);
    if (decoded) {
      canvas.hidden = false;
      if (canvas.width !== decoded.width) canvas.width = decoded.width;
      if (canvas.height !== decoded.height) canvas.height = decoded.height;
      const ctx = canvas.getContext("2d");
      if (ctx) {
        const img = new ImageData(decoded.rgba, decoded.width, decoded.height);
        ctx.putImageData(img, 0, 0);
        renderedFramebuffer = true;
      }
    }
  }

  if (!renderedFramebuffer && activeSystem) {
    canvas.hidden = activeSystem.capabilities.display === "text-stream";
    if (!canvas.hidden) {
      const w = activeSystem.limits.width || 160;
      const h = activeSystem.limits.height || 160;
      if (canvas.width !== w) canvas.width = w;
      if (canvas.height !== h) canvas.height = h;
      const ctx = canvas.getContext("2d");
      if (ctx) {
        ctx.fillStyle = "#0b1118";
        ctx.fillRect(0, 0, w, h);
      }
    }
  }

  const textOutput =
    activeAdapter && typeof activeAdapter.getTextOutput === "function"
      ? activeAdapter.getTextOutput()
      : frame && typeof frame.text === "string"
        ? frame.text
        : "";
  if (textOutput) {
    textEl.hidden = false;
    textEl.textContent = textOutput;
  } else {
    textEl.hidden = true;
    textEl.textContent = "";
  }
  lastRenderMs = performance.now() - t0;
}

function stopRunLoop() {
  if (runningTimer !== null) {
    clearInterval(runningTimer);
    runningTimer = null;
  }
  vmAudio.suspend();
}

function updateSwitcherSelection(systemId) {
  const select = $("system-select");
  if (select && select.value !== systemId) {
    select.value = systemId;
  }
  const nav = document.querySelector("[data-system-switcher]");
  if (!nav) return;
  for (const a of nav.querySelectorAll("a[data-system-id]")) {
    if (a.getAttribute("data-system-id") === systemId) {
      a.setAttribute("aria-current", "page");
    } else {
      a.removeAttribute("aria-current");
    }
  }
}

function mountSwitcher(framingParams) {
  const nav = document.querySelector("[data-system-switcher]");
  const select = $("system-select");
  if (!nav || !select) return;

  const systems = defaultRegistry.list();
  nav.replaceChildren();
  select.replaceChildren();

  for (const sys of systems) {
    const href = appendFraming(buildSystemRoute(sys.systemId), framingParams);
    const link = document.createElement("a");
    link.className = "switcher-link";
    link.setAttribute("href", href);
    link.setAttribute("data-system-id", sys.systemId);
    link.textContent = sys.displayName;
    link.addEventListener("click", (ev) => {
      if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey || ev.button !== 0) return;
      ev.preventDefault();
      history.pushState(null, "", href);
      void activateSystem(sys.systemId, null, null, framingParams);
    });
    nav.appendChild(link);

    const opt = document.createElement("option");
    opt.value = sys.systemId;
    opt.textContent = `${sys.displayName} (${sys.systemId})`;
    select.appendChild(opt);
  }

  select.addEventListener("change", () => {
    const targetId = select.value;
    if (!defaultRegistry.has(targetId)) return;
    const href = appendFraming(buildSystemRoute(targetId), framingParams);
    history.pushState(null, "", href);
    void activateSystem(targetId, null, null, framingParams);
  });
}

async function importAdapterModule(sys) {
  const rel = sys.adapterModule.replace(/^pkgs\/id-explorer\/platforms\//, "../platforms/");
  if (!adapterModuleCache.has(rel)) {
    adapterModuleCache.set(rel, await import(rel));
  }
  return adapterModuleCache.get(rel);
}

async function fetchCoreBytes(systemId) {
  const spec = CORE_WASM_PATHS[systemId];
  if (!spec) return null;
  if (!coreBytesCache.has(spec.url)) {
    const resp = await fetch(spec.url);
    if (!resp.ok) {
      throw new Error(`core WASM ${spec.url} returned HTTP ${resp.status}`);
    }
    coreBytesCache.set(spec.url, new Uint8Array(await resp.arrayBuffer()));
  }
  const bytes = coreBytesCache.get(spec.url);
  return { ...(spec.extra || {}), [spec.optionKey]: bytes };
}

export async function fetchPublishedCartridges(systemId, requestedAppId, fetchImpl = fetch) {
  const first = await firstPublishedCartridges(systemId, fetchImpl);
  if (!requestedAppId) return first;
  const selected = first.find(item => item.appId === requestedAppId);
  if (selected) return [...first.filter(item => item !== selected), selected];
  // A typed window can stop before this exact published cartridge. Resolve
  // just its visible ID and never accumulate traversed pages or link targets.
  try {
    const res = await fetchImpl("/try/store/api?id=" + encodeURIComponent(requestedAppId));
    if (res.ok) {
      const entry = extractPublishedCartridgesFromStore(await res.json(), systemId)
        .find(item => item.appId === requestedAppId);
      if (entry) return [...first, entry];
    }
  } catch { /* An unavailable listing grants no fallback access. */ }
  return first;
}

async function firstPublishedCartridges(systemId, fetchImpl) {
  if (!systemId) return [];
  if (publishedCartsCache.has(systemId)) {
    return publishedCartsCache.get(systemId);
  }
  let entries = [];
  try {
    const resp = await fetchImpl(`/try/store/api?kind=cartridge&systemId=${encodeURIComponent(systemId)}`);
    if (resp.ok) {
      const json = await resp.json();
      entries = extractPublishedCartridgesFromStore(json, systemId);
    } else {
      const fallback = await fetchImpl("/try/store/api");
      if (fallback.ok) {
        const json = await fallback.json();
        entries = extractPublishedCartridgesFromStore(json, systemId);
      }
    }
  } catch {
    entries = [];
  }
  publishedCartsCache.set(systemId, entries);
  return entries;
}

function updateActiveAppBanner(entry) {
  const banner = $("active-app-banner");
  const label = $("active-app-label");
  const link = $("active-app-link");
  if (!banner || !label || !link) return;
  if (entry && entry.isRocApp && entry.appId) {
    label.textContent = `Packaged Roc/WASM App: ${entry.title || entry.appId}`;
    link.setAttribute("href", entry.playerUrl || `/try/player/?app=${encodeURIComponent(entry.appId)}`);
    link.textContent = "Open in Full Player →";
    banner.hidden = false;
  } else if (entry && entry.isPublished && entry.appId) {
    const safeHref = sanitizeSameOriginAppUrl(entry.appUrl, entry.appId);
    label.textContent = `Published Launchpad cartridge: ${entry.title || entry.appId}`;
    link.textContent = "Go to App →";
    if (safeHref) {
      link.setAttribute("href", safeHref);
      banner.hidden = false;
    } else {
      banner.hidden = true;
    }
  } else {
    banner.hidden = true;
  }
}

function refreshDebuggerPanel(force = false) {
  const mount = $("debugger-mount");
  const toggleBtn = $("btn-toggle-debugger");
  if (toggleBtn) {
    toggleBtn.setAttribute("aria-expanded", String(debuggerController.state.open));
  }
  if (!mount) return;
  const now = typeof performance !== "undefined" ? performance.now() : Date.now();
  if (!debuggerController.shouldRefreshNow(now, force)) return;

  const vm = debuggerController.getViewModel(activeAdapter, {
    running: runningTimer !== null,
    systemName: activeSystem?.displayName || "",
    stepMode: activeSystem?.capabilities?.stepMode || "frame",
  });
  const handlers = {
    onToggleOpen(isOpen) {
      debuggerController.setOpen(isOpen);
      if (toggleBtn) toggleBtn.setAttribute("aria-expanded", String(isOpen));
      if (isOpen) refreshDebuggerPanel(true);
    },
    onRun() {
      startRunLoop();
    },
    onPause() {
      pauseExecution();
    },
    onStep() {
      stepFrameOnce();
    },
    onStepFrame() {
      stepFrameOnce();
    },
    onStepInstr() {
      stepInstrOnce();
    },
    onAddBreakpoint(raw) {
      debuggerController.addBreakpoint(raw);
      refreshDebuggerPanel(true);
    },
    onRemoveBreakpoint(addr) {
      debuggerController.removeBreakpoint(addr);
      refreshDebuggerPanel(true);
    },
    onToggleBreakpoint(addr) {
      debuggerController.toggleBreakpoint(addr);
      refreshDebuggerPanel(true);
    },
    onClearBreakpoints() {
      debuggerController.clearBreakpoints();
      refreshDebuggerPanel(true);
    },
    onJumpAddress(raw) {
      debuggerController.jumpTo(raw, vm.memorySize || 0xffffffff);
      refreshDebuggerPanel(true);
    },
    onPrevPage() {
      debuggerController.prevPage();
      refreshDebuggerPanel(true);
    },
    onNextPage() {
      debuggerController.nextPage(vm.memorySize || 0);
      refreshDebuggerPanel(true);
    },
    onSearchMemory(query) {
      debuggerController.search(activeAdapter, query);
      refreshDebuggerPanel(true);
    },
    onPokeMemory(rawAddr, rawByte) {
      debuggerController.poke(activeAdapter, rawAddr, rawByte);
      refreshDebuggerPanel(true);
    },
  };

  if (!debuggerPanelView) {
    debuggerPanelView = createDebuggerPanelView(mount, document, handlers);
  }
  debuggerPanelView.update(vm, handlers);
}

function resolveSystemLeaderboardScope() {
  if (activeCartEntry?.appId && typeof activeCartEntry.appId === "string") {
    return activeCartEntry.appId.trim();
  }
  if (activeCartEntry?.cartridgeId && typeof activeCartEntry.cartridgeId === "string") {
    return activeCartEntry.cartridgeId.trim();
  }
  if (activeSystem?.systemId) return activeSystem.systemId;
  return null;
}

/**
 * Safe zero-impact host telemetry resolver (Finding #11):
 * - Import-gated / trace-gated systems (`wasm4`, `microw8`, `pico8`, `tic80`,
 *   `liko12`, `pyxel`, `lowres-nx`, `makecode-arcade`) default to `true` unless
 *   explicitly disabled by the user or cartridge manifest (`enableTelemetry: false`).
 * - `uxn` stays strictly opt-in (`false` by default) so port `0xF0` is never
 *   intercepted unless the user checks `#toggle-vm-telemetry` or the cartridge
 *   manifest explicitly sets `enableTelemetry: true`.
 * - Other systems default to `false` unless explicitly opted in.
 */
function normalizeTelemetrySystemKey(sys) {
  const raw = typeof sys === "string" ? sys : sys?.systemId || "";
  return typeof raw === "string" ? raw.trim().toLowerCase() : "";
}

export function resolveVmTelemetryEnabled(sys, cartEntry = null, checkboxEl = null) {
  const systemId = normalizeTelemetrySystemKey(sys) || null;
  const userModified =
    checkboxEl?.dataset?.userModified === "1" || checkboxEl?.userModified === true;
  if (userModified && typeof checkboxEl?.checked === "boolean") {
    return Boolean(checkboxEl.checked);
  }
  if (typeof cartEntry?.enableTelemetry === "boolean") {
    return cartEntry.enableTelemetry;
  }
  if (cartEntry?.quirks?.idTelemetryV1 === true) {
    return true;
  }
  let defaultEnabled = false;
  if (systemId === "uxn") {
    defaultEnabled = false;
  } else if (systemId && ZERO_IMPACT_TELEMETRY_SYSTEMS.has(systemId)) {
    defaultEnabled = true;
  }
  const autoSynced = checkboxEl?.dataset?.autoSynced === "1";
  if (!defaultEnabled && !autoSynced && checkboxEl?.checked === true) {
    return true;
  }
  return defaultEnabled;
}

function syncVmTelemetryCheckbox(sys, cartEntry = null) {
  const el = typeof document !== "undefined" ? $("toggle-vm-telemetry") : null;
  const sysKey = normalizeTelemetrySystemKey(sys);
  const hasSysOverride = Boolean(sysKey && vmTelemetryUserOverrides.has(sysKey));
  if (hasSysOverride) {
    const overrideVal = Boolean(vmTelemetryUserOverrides.get(sysKey));
    if (el) {
      el.checked = overrideVal;
      if (el.dataset) {
        el.dataset.userModified = "1";
        delete el.dataset.autoSynced;
      }
    }
    return resolveVmTelemetryEnabled(
      sys,
      cartEntry,
      el ?? { checked: overrideVal, userModified: true, dataset: { userModified: "1" } },
    );
  }
  const resolved = resolveVmTelemetryEnabled(sys, cartEntry, null);
  if (el) {
    el.checked = resolved;
    if (el.dataset) {
      el.dataset.autoSynced = "1";
      delete el.dataset.userModified;
    }
  }
  return resolved;
}

/**
 * Choose how replay verification supplies ROM bytes to `/try/runs/:runId/verify`:
 * - Vendored cartridges: server resolves ROM bytes via `resolveRomBytes`.
 * - Non-vendored (published/local/fixture) ROMs > 4 MiB (up to 16 MiB): binary `PUT /try/runs/:runId/rom`.
 * - Non-vendored (published/local/fixture) ROMs <= 4 MiB: inline `romBase64` in `/verify` JSON.
 */
export function selectReplayRomUploadStrategy({
  isVendored = false,
  isPublished = false,
  romByteLength = 0,
} = {}) {
  void isPublished;
  if (isVendored) return "server_resolved";
  if (!Number.isFinite(romByteLength) || romByteLength <= 0) return "none";
  if (romByteLength > BINARY_ROM_UPLOAD_MAX_BYTES) return "too_large";
  if (romByteLength > INLINE_ROM_BASE64_MAX_BYTES) return "binary_put";
  return "inline_base64";
}

const MAX_SPLIT_MS = 86_400_000;
const MAX_SPLITS_COUNT = 64;

/**
 * Parse a comma- or whitespace-separated list of positive millisecond split times,
 * bounded to `TIME_TRIAL_METRICS_SCHEMA.splitsMs` (`(0, 86_400_000]`, max 64 entries).
 */
export function parseSplitsMsInput(raw) {
  if (typeof raw !== "string") return undefined;
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  const parts = trimmed.split(/[\s,]+/).filter(Boolean);
  const out = [];
  for (const part of parts) {
    if (out.length >= MAX_SPLITS_COUNT) break;
    const n = Number(part);
    if (!Number.isFinite(n) || n <= 0 || n > MAX_SPLIT_MS) continue;
    const rounded = Math.round(n * 1000) / 1000;
    if (Number.isFinite(rounded) && rounded > 0 && rounded <= MAX_SPLIT_MS) {
      out.push(rounded);
    }
  }
  return out.length > 0 ? out : undefined;
}

function bytesToBase64(bytes) {
  if (!(bytes instanceof Uint8Array) || bytes.byteLength === 0) return "";
  if (typeof btoa === "function") {
    const CHUNK = 8192;
    let binary = "";
    for (let i = 0; i < bytes.byteLength; i += CHUNK) {
      const slice = bytes.subarray(i, Math.min(i + CHUNK, bytes.byteLength));
      binary += String.fromCharCode.apply(null, slice);
    }
    return btoa(binary);
  }
  if (typeof Buffer !== "undefined") {
    return Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString("base64");
  }
  return "";
}

function isAutoSubmitReplayEnabled() {
  const el = typeof document !== "undefined" ? $("toggle-auto-submit-replay") : null;
  return Boolean(el && el.checked);
}

/**
 * Upload and verify the current recorded VM replay via `/try/runs/start`,
 * chunked `/frames`, optional binary `PUT /try/runs/:runId/rom` (> 4 MiB),
 * and `/verify`. Guards against concurrent in-flight submissions and
 * deduplicates automatic triggers by `(cartridgeSha256, frameCount, terminalFrame)`.
 */
export async function submitCurrentReplay({ trigger = "manual", boardId = null } = {}) {
  if (!activeAdapter || typeof activeAdapter.getReplayRecording !== "function") {
    if (trigger === "manual") {
      setStatus("No active recorded replay to verify.", "degraded");
    }
    return { ok: false, code: "no_recording" };
  }
  const appScope = resolveSystemLeaderboardScope();
  if (!appScope || isSystemPoolExcluded(appScope)) {
    if (trigger === "manual") {
      setStatus("Pool cartridges cannot submit leaderboard replays.", "degraded");
    }
    return { ok: false, code: "pool_excluded" };
  }
  if (replaySubmitInFlight) {
    return { ok: false, code: "in_flight" };
  }
  const recording = activeAdapter.getReplayRecording();
  const frameCount =
    Number.isInteger(recording?.totalFrames) && recording.totalFrames >= 0
      ? recording.totalFrames
      : 0;
  if (trigger !== "manual" && frameCount <= 0) {
    return { ok: false, code: "no_frames" };
  }
  const cartSha = recording?.cartridgeSha256 || activeCartDigest || "";
  const hud =
    typeof activeAdapter.getLiveWatchHud === "function"
      ? activeAdapter.getLiveWatchHud()
      : null;
  const terminalFrame = hud?.terminal ? (hud.frameIndex ?? frameCount) : -1;
  const resolvedBoardId = boardId || activeReplayBoardId || "main";
  const dedupKey = `${cartSha}:${frameCount}:${terminalFrame}:${resolvedBoardId}`;
  if (trigger !== "manual" && dedupKey === lastAutoSubmittedReplayKey) {
    return { ok: false, code: "duplicate_auto_submit" };
  }

  replaySubmitInFlight = true;
  try {
    const { header, frames } = encodeVmReplayToRunFrames(recording, {
      appId: appScope,
      modeRoot: "system",
      boardId: resolvedBoardId,
      startedAt: Date.now(),
      consent: { privateArchive: true, publicGraph: true },
    });
    setStatus(
      trigger === "manual"
        ? "Uploading replay for server verification…"
        : `Auto-submitting replay (${trigger}) for server verification…`,
      supportMode,
    );
    const startRes = await fetch("/try/runs/start", {
      method: "POST",
      credentials: "same-origin",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ header }),
    });
    if (!startRes.ok) {
      setStatus(`Replay start rejected (HTTP ${startRes.status}).`, "degraded");
      return { ok: false, code: "start_rejected", status: startRes.status };
    }
    const FRAME_CHUNK_SIZE = 512;
    for (let offset = 0; offset < frames.length; offset += FRAME_CHUNK_SIZE) {
      const chunk = frames.slice(offset, offset + FRAME_CHUNK_SIZE);
      const framesRes = await fetch(`/try/runs/${encodeURIComponent(header.runId)}/frames`, {
        method: "POST",
        credentials: "same-origin",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ frames: chunk }),
      });
      if (!framesRes.ok) {
        setStatus(`Replay frames upload failed (HTTP ${framesRes.status}).`, "degraded");
        return { ok: false, code: "frames_failed", status: framesRes.status };
      }
    }

    const romLen = activeCartBytes instanceof Uint8Array ? activeCartBytes.byteLength : 0;
    const romStrategy = selectReplayRomUploadStrategy({
      isVendored: activeCartEntry?.isVendored === true,
      isPublished: activeCartEntry?.isPublished === true,
      romByteLength: romLen,
    });
    if (romStrategy === "too_large") {
      setStatus(
        `ROM exceeds 16 MiB verification upload limit (${romLen} B).`,
        "degraded",
      );
      return { ok: false, code: "rom_too_large" };
    }
    if (romStrategy === "binary_put") {
      const romRes = await fetch(`/try/runs/${encodeURIComponent(header.runId)}/rom`, {
        method: "PUT",
        credentials: "same-origin",
        headers: { "content-type": "application/octet-stream" },
        body: activeCartBytes,
      });
      if (!romRes.ok) {
        setStatus(`Binary ROM upload failed (HTTP ${romRes.status}).`, "degraded");
        return { ok: false, code: "rom_upload_failed", status: romRes.status };
      }
    }

    const verifyBodyPayload = {
      boardId: resolvedBoardId,
      ...(romStrategy === "inline_base64" ? { romBase64: bytesToBase64(activeCartBytes) } : {}),
    };
    const verifyRes = await fetch(`/try/runs/${encodeURIComponent(header.runId)}/verify`, {
      method: "POST",
      credentials: "same-origin",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(verifyBodyPayload),
    });
    const verifyBody = await verifyRes.json().catch(() => ({}));
    if (!verifyRes.ok || verifyBody.ok === false) {
      setStatus(
        `Replay verification failed: ${verifyBody.reason || verifyBody.error || `HTTP ${verifyRes.status}`}`,
        "degraded",
      );
      return { ok: false, code: "verify_failed", body: verifyBody };
    }
    if (trigger !== "manual") {
      lastAutoSubmittedReplayKey = dedupKey;
    }
    const tier = verifyBody.verificationTier || "verified_replay";
    setStatus(
      `Replay verified (${Object.hasOwn(SYSTEM_VERIFICATION_TIER_LABELS, tier) ? SYSTEM_VERIFICATION_TIER_LABELS[tier] : tier}${typeof verifyBody.score === "number" && Number.isFinite(verifyBody.score) ? ` · score ${verifyBody.score}` : ""}).`,
      "supported",
    );
    if ($("leaderboard-panel")?.open) {
      void refreshLeaderboardDrawer();
    }
    return { ok: true, verifyBody };
  } catch (err) {
    setStatus(
      `Replay submission failed: ${err instanceof Error ? err.message : "network error"}`,
      "degraded",
    );
    return { ok: false, code: "network_error", error: err };
  } finally {
    replaySubmitInFlight = false;
  }
}

function wrapAdapterForCartridge(rawAdapter, opts) {
  const { sys, entry, romSha256, coreWasmSha256 = null } = opts || {};
  if (!rawAdapter || !sys) return rawAdapter;
  lastAutoSubmittedReplayKey = null;
  lastObservedWatchTerminal = false;
  lastObservedWatchLevel = null;
  const watchDescriptor =
    findWatchDescriptor({
      systemId: sys.systemId,
      cartridgeSha256: romSha256 || null,
      cartridgeId: entry?.cartridgeId || null,
    }) || null;
  activeWatchDescriptor = watchDescriptor;
  const enableTelemetry = syncVmTelemetryCheckbox(sys, entry);
  const wrapped = createRecordedAdapter(rawAdapter, {
    systemId: sys.systemId,
    profileId: sys.profileId,
    cartridgeId: entry?.cartridgeId || `${sys.systemId}/${entry?.slug || "local"}`,
    cartridgeSha256: romSha256 || null,
    coreWasmSha256: coreWasmSha256 || activeCoreWasmSha256 || null,
    watchDescriptor,
    enableTelemetry,
  });
  activeAdapter = wrapped;
  return wrapped;
}

function metricUnitFromKey(metric) {
  if (metric === "timeMs" || metric === "bestLapMs" || metric === "ms") return "ms";
  if (metric === "completionPct" || metric === "pct") return "pct";
  if (metric === "winRate" || metric === "ratio") return "ratio";
  if (metric === "kda") return "kda";
  if (metric === "elo") return "elo";
  if (metric === "frames") return "frames";
  if (metric === "moves") return "moves";
  return "points";
}

function refreshWatchHud() {
  const hudSection = $("ram-watch-hud");
  const badgeEl = $("watch-hud-badge");
  const metricsEl = $("watch-hud-metrics");
  if (!hudSection || !badgeEl || !metricsEl) return;
  metricsEl.replaceChildren();

  const hud =
    activeAdapter && typeof activeAdapter.getLiveWatchHud === "function"
      ? activeAdapter.getLiveWatchHud()
      : null;

  if (!hud) {
    hudSection.hidden = !activeCartEntry;
    badgeEl.textContent = "No RAM-watch descriptor (automatic replay & local PB active)";
    return;
  }

  hudSection.hidden = false;
  badgeEl.textContent = `${hud.descriptorId} · ${hud.valid ? "Valid" : `Invalid (${hud.violationsCount})`} · F${hud.frameIndex}`;

  const addItem = (labelText, valueText) => {
    const wrap = document.createElement("div");
    wrap.className = "watch-hud-item";
    const dt = document.createElement("dt");
    dt.textContent = labelText;
    const dd = document.createElement("dd");
    dd.textContent = String(valueText);
    wrap.appendChild(dt);
    wrap.appendChild(dd);
    metricsEl.appendChild(wrap);
  };

  if (hud.primaryBoard) {
    const pb = hud.primaryBoard;
    addItem(
      pb.label || pb.boardId || "Score",
      formatMetricValue(pb.value, { unit: metricUnitFromKey(pb.metric) }),
    );
  }
  if (Array.isArray(hud.boards)) {
    for (const board of hud.boards.slice(1, 5)) {
      addItem(
        board.label || board.boardId,
        formatMetricValue(board.value, { unit: metricUnitFromKey(board.metric) }),
      );
    }
  }
  if (hud.currentLevel !== null && hud.currentLevel !== undefined) {
    addItem("Level", String(hud.currentLevel));
  }
  if (hud.combat && typeof hud.combat === "object") {
    const c = hud.combat;
    if (Number.isFinite(c.wins) || Number.isFinite(c.losses)) {
      const w = Number.isFinite(c.wins) ? c.wins : 0;
      const l = Number.isFinite(c.losses) ? c.losses : 0;
      const d = Number.isFinite(c.draws) ? c.draws : 0;
      addItem("W-L-D", `${w}-${l}-${d}`);
    }
    if (Number.isFinite(c.kills) || Number.isFinite(c.deaths) || Number.isFinite(c.assists)) {
      const k = Number.isFinite(c.kills) ? c.kills : 0;
      const d = Number.isFinite(c.deaths) ? c.deaths : 0;
      const a = Number.isFinite(c.assists) ? c.assists : 0;
      if (k >= 0 && d >= 0 && a >= 0) {
        const kda = computeKda(k, d, a);
        addItem("KDA", `${k}/${d}/${a} (${Number.isFinite(kda) ? kda.toFixed(2) : "0.00"})`);
      }
    }
  }
  if (hud.fields && typeof hud.fields === "object") {
    let extraCount = 0;
    for (const [k, v] of Object.entries(hud.fields)) {
      if (extraCount >= 6) break;
      if (v === null || v === undefined) continue;
      addItem(k, String(v));
      extraCount += 1;
    }
  }

  // Finding #8 UI: automatic replay verification on terminal flip or level-board progression.
  const isTerminalNow = Boolean(hud?.terminal);
  const prevTerminal = lastObservedWatchTerminal;
  lastObservedWatchTerminal = isTerminalNow;

  const curLevel = hud?.currentLevel ?? null;
  const prevLevel = lastObservedWatchLevel;
  if (curLevel !== null && curLevel !== undefined) {
    lastObservedWatchLevel = curLevel;
  }

  if (isAutoSubmitReplayEnabled()) {
    if (!prevTerminal && isTerminalNow) {
      void submitCurrentReplay({ trigger: "terminal" });
    } else if (
      prevLevel !== null &&
      prevLevel !== undefined &&
      curLevel !== null &&
      curLevel !== undefined &&
      Number(curLevel) > Number(prevLevel) &&
      Array.isArray(hud?.boards)
    ) {
      const levelBoard = hud.boards.find(
        (b) =>
          b &&
          typeof b.boardId === "string" &&
          (b.boardId.startsWith("level:") || b.metric === "level" || b.category === "level_progress"),
      );
      if (levelBoard) {
        void submitCurrentReplay({ trigger: "level_advance", boardId: levelBoard.boardId });
      }
    }
  }
}

function refreshReplayUi() {
  const statusEl = $("replay-status");
  const scrubber = $("replay-scrubber");
  const frameLabel = $("replay-frame-label");
  const cpWrap = $("replay-checkpoints");

  const cps =
    activeAdapter && typeof activeAdapter.listCheckpoints === "function"
      ? activeAdapter.listCheckpoints()
      : [];
  const stats =
    activeAdapter && typeof activeAdapter.getKeyframeStats === "function"
      ? activeAdapter.getKeyframeStats()
      : null;
  const diag =
    activeAdapter && typeof activeAdapter.getDiagnostics === "function"
      ? activeAdapter.getDiagnostics() || {}
      : {};
  const totalFrames = Number.isInteger(diag.frameCount) && diag.frameCount >= 0 ? diag.frameCount : 0;
  const maxFrame = Math.max(totalFrames, cps.length ? cps[cps.length - 1].frame : 0);

  if (statusEl) {
    statusEl.textContent = `REC · ${totalFrames} frames · ${cps.length} checkpoints${stats?.tier ? ` (Tier ${stats.tier})` : ""}`;
  }
  if (scrubber) {
    scrubber.max = String(maxFrame);
    if (!scrubberDragging) {
      scrubber.value = String(Math.min(totalFrames, maxFrame));
    }
  }
  if (frameLabel) {
    frameLabel.textContent = `Frame ${totalFrames} / ${maxFrame}`;
  }
  if (cpWrap) {
    cpWrap.replaceChildren();
    const recentCps = cps.slice(-12);
    for (const cp of recentCps) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "dbg-match-pill";
      btn.textContent = `F${cp.frame}${cp.hasKeyframe ? " ★" : ""}`;
      btn.addEventListener("click", async () => {
        stopRunLoop();
        if (typeof activeAdapter?.seekToFrame !== "function") return;
        const seekRes = await activeAdapter.seekToFrame(cp.frame);
        renderFrameToDom();
        refreshReplayAndWatchUi();
        refreshDebuggerPanel(true);
        if (seekRes && seekRes.ok === false) {
          setStatus(`Seek failed: ${seekRes.reason || seekRes.code}`, "degraded");
        } else {
          setStatus(`Seeked to checkpoint frame ${cp.frame}.`, supportMode);
        }
      });
      cpWrap.appendChild(btn);
    }
  }
}

function refreshReplayAndWatchUi() {
  refreshWatchHud();
  refreshReplayUi();
}

export function loadLocalPersonalBest(sys, cartEntry, cartDigest) {
  const identity = resolveSaveLookupIdentity({
    adapter: activeAdapter,
    activeSystem: sys || activeSystem,
    activeCartDigest: cartDigest ?? activeCartDigest,
    activeCartEntry: cartEntry ?? activeCartEntry,
  });
  if (!identity.systemId || !identity.profileId || !identity.sha256) return null;

  try {
    const inMem = pbStore.get(identity.systemId, identity.profileId, identity.sha256);
    if (inMem) return inMem;
  } catch {
    // ignore memory lookup error
  }
  try {
    if (typeof localStorage !== "undefined" && typeof localStorage.getItem === "function") {
      const key = buildPersonalBestKey({
        systemId: identity.systemId,
        profileId: identity.profileId,
        cartDigestSha256: identity.sha256,
      });
      const raw = localStorage.getItem(key);
      if (raw) {
        const parsed = JSON.parse(raw);
        const val = validatePersonalBestEnvelope(parsed, {
          systemId: identity.systemId,
          profileId: identity.profileId,
          sha256: identity.sha256,
        });
        if (val.ok) {
          pbStore.put(val.value);
          return val.value;
        }
      }
    }
  } catch {
    // ignore storage read error
  }
  return null;
}

const SYSTEM_POOL_STRIP_RE = /[\p{M}\p{Cc}\p{Cf}\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]+/gu;

function isSystemPoolExcluded(val) {
  if (typeof val !== "string" || !val) return false;
  if (isPoolExcludedScope(val)) return true;
  if (typeof val.isWellFormed === "function" && !val.isWellFormed()) return true;
  let text = val.replace(SYSTEM_POOL_STRIP_RE, "");
  for (let i = 0; i < 16 && text.includes("%"); i++) {
    try {
      const next = decodeURIComponent(text);
      if (next === text) break;
      text = next.replace(SYSTEM_POOL_STRIP_RE, "");
    } catch {
      return true;
    }
  }
  if (text.includes("%")) return true;
  const canonical = text
    .normalize("NFD")
    .replace(SYSTEM_POOL_STRIP_RE, "")
    .normalize("NFKC")
    .replace(SYSTEM_POOL_STRIP_RE, "");
  if (isPoolExcludedScope(canonical)) return true;
  if (/[/:\\]/.test(canonical)) {
    for (const seg of canonical.split(/[/:\\]+/).filter(Boolean)) {
      if (isPoolExcludedScope(seg)) return true;
    }
  }
  return false;
}

export function saveLocalPersonalBestRecord(sys, cartEntry, cartDigest, record) {
  const effSys = sys || activeSystem;
  const effCart = cartEntry ?? activeCartEntry;
  if (
    isSystemPoolExcluded(effCart?.cartridgeId) ||
    isSystemPoolExcluded(effCart?.appId) ||
    isSystemPoolExcluded(effCart?.slug) ||
    isSystemPoolExcluded(effSys?.systemId) ||
    (effSys?.systemId && effCart?.slug && isSystemPoolExcluded(`${effSys.systemId}/${effCart.slug}`))
  ) {
    return { ok: false, code: "pool_excluded", reason: "Pool has no personal bests." };
  }
  const identity = resolveSaveLookupIdentity({
    adapter: activeAdapter,
    activeSystem: effSys,
    activeCartDigest: cartDigest ?? activeCartDigest,
    activeCartEntry: effCart,
  });
  if (!identity.systemId || !identity.profileId || !identity.sha256) {
    return { ok: false, code: "missing_identity", reason: "No loaded cartridge SHA-256." };
  }
  const existing = loadLocalPersonalBest(sys, cartEntry, cartDigest);
  const baseEnv =
    existing ||
    createPersonalBestEnvelope({
      systemId: identity.systemId,
      profileId: identity.profileId,
      cartId: (cartEntry || activeCartEntry)?.cartridgeId || `${identity.systemId}/local`,
      sha256: identity.sha256,
      records: [],
      updatedAt: Date.now(),
    });
  const res = upsertPersonalBestRecord(baseEnv, {
    ...record,
    trust: "self_reported",
    recordedAt: Date.now(),
  });
  if (!res.ok) return res;
  pbStore.put(res.envelope);
  try {
    if (typeof localStorage !== "undefined" && typeof localStorage.setItem === "function") {
      const key = buildPersonalBestKey({
        systemId: identity.systemId,
        profileId: identity.profileId,
        cartDigestSha256: identity.sha256,
      });
      localStorage.setItem(key, JSON.stringify(res.envelope));
    }
  } catch {
    // ignore quota / private mode
  }
  return res;
}

function refreshPersonalBestUi() {
  const listEl = $("pb-list");
  const badgeEl = $("pb-count-badge");
  if (!listEl) return;
  listEl.replaceChildren();
  const env = loadLocalPersonalBest(activeSystem, activeCartEntry, activeCartDigest);
  const records = Array.isArray(env?.records) ? env.records : [];
  if (badgeEl) badgeEl.textContent = `${records.length} PBs`;
  if (!records.length) {
    const li = document.createElement("li");
    li.className = "pb-row";
    li.textContent = "No local personal bests recorded for this cartridge yet.";
    listEl.appendChild(li);
    return;
  }
  for (const rec of records) {
    const li = document.createElement("li");
    li.className = "pb-row";
    const head = document.createElement("strong");
    const valStr = formatMetricValue(rec.value, { unit: metricUnitFromKey(rec.metric) });
    head.textContent = `${rec.boardId} · ${valStr}`;
    li.appendChild(head);
    const meta = document.createElement("span");
    const parts = ["Unverified · Local PB"];
    if (rec.levelId) parts.push(`Level ${rec.levelId}`);
    if (rec.combat) {
      const c = rec.combat;
      if (Number.isFinite(c.wins) || Number.isFinite(c.losses)) {
        parts.push(`${c.wins ?? 0}W-${c.losses ?? 0}L`);
      }
      if (Number.isFinite(c.kills) || Number.isFinite(c.deaths)) {
        const k = Number.isFinite(c.kills) ? c.kills : 0;
        const d = Number.isFinite(c.deaths) ? c.deaths : 0;
        const a = Number.isFinite(c.assists) ? c.assists : 0;
        if (k >= 0 && d >= 0 && a >= 0) {
          parts.push(`${k}/${d}/${a} (KDA ${computeKda(k, d, a).toFixed(2)})`);
        }
      }
    }
    meta.textContent = parts.join(" · ");
    li.appendChild(meta);
    listEl.appendChild(li);
  }
}

async function refreshLeaderboardDrawer() {
  const mount = $("leaderboard-mount");
  const select = $("leaderboard-board-select");
  const toggle = $("leaderboard-show-self-reported");
  const badge = $("leaderboard-tier-badge");
  if (!mount) return;

  const scope = resolveSystemLeaderboardScope();
  if (!scope || isSystemPoolExcluded(scope)) {
    mount.replaceChildren();
    const p = document.createElement("p");
    p.className = "dbg-muted";
    p.textContent = isSystemPoolExcluded(scope)
      ? "Pool has no leaderboard."
      : "Select a cartridge to view leaderboards.";
    mount.appendChild(p);
    return;
  }

  leaderboardAbort?.abort();
  leaderboardAbort = typeof AbortController === "function" ? new AbortController() : null;
  const signal = leaderboardAbort?.signal;

  const SYSTEM_VERIFIED_PROVENANCE = new Set([
    "verified", "audited", "verified_tier",
    "verified_roc", "verified_replay", "verified_ram_watch", "verified_host_abi",
  ]);
  const normSystemProv = (v) =>
    typeof v === "string" ? v.trim().toLowerCase().replace(/[\s-]+/g, "_") : "";
  const isStrictVerifiedSystemRow = (r) => {
    if (!r || typeof r !== "object") return false;
    const tier = normalizeVerificationTier(r.verificationTier, r.trust);
    if (!isVerifiedTier(tier)) return false;
    for (const raw of [r.verificationTier, r.trust, r.tier]) {
      if (raw !== undefined && raw !== null && raw !== "") {
        const tok = normSystemProv(raw);
        if (!tok || !SYSTEM_VERIFIED_PROVENANCE.has(tok)) return false;
      }
    }
    return true;
  };
  const systemPlayerName = (row) => {
    for (const candidate of [row?.displayName, row?.name, row?.player]) {
      if (
        typeof candidate === "string" &&
        candidate.trim() &&
        !/^(?:[ug]-[a-f0-9]+|[a-f0-9]{64})$/i.test(candidate.trim())
      ) {
        return candidate.trim().slice(0, 40);
      }
    }
    return "Player";
  };

  if (scope !== lastLeaderboardScope) {
    lastLeaderboardScope = scope;
    if (userToggledSelfReportedForScope !== scope) {
      userToggledSelfReportedForScope = null;
      if (toggle) toggle.checked = false;
    }
  }

  const userExplicitlyToggled = userToggledSelfReportedForScope === scope;
  let showSelfReported = Boolean(toggle?.checked);
  const selectedBoard = select?.value || activeReplayBoardId || "main";
  activeReplayBoardId = selectedBoard;
  if (badge) badge.textContent = showSelfReported ? "Verified + Unverified" : "Verified";

  const params = new URLSearchParams();
  params.set("scope", scope);
  params.set("boardId", selectedBoard);
  params.set("trust", "verified_tier");
  if (showSelfReported) {
    params.set("includeSelfReported", "1");
  } else if (userExplicitlyToggled) {
    params.set("includeSelfReported", "0");
  }

  mount.replaceChildren();
  const loading = document.createElement("p");
  loading.className = "dbg-muted";
  loading.textContent = "Loading leaderboard…";
  mount.appendChild(loading);

  try {
    const resp = await fetch(`/try/league/api?${params.toString()}`, {
      cache: "no-store",
      ...(signal ? { signal } : {}),
    });
    if (signal?.aborted) return;
    if (!resp.ok) {
      mount.replaceChildren();
      const errP = document.createElement("p");
      errP.className = "dbg-muted";
      errP.textContent = `Leaderboard unavailable (HTTP ${resp.status}).`;
      mount.appendChild(errP);
      return;
    }
    const body = await resp.json();
    if (signal?.aborted) return;

    const isDefaultSelfReportedFallback =
      !userExplicitlyToggled && body.defaultIncludeSelfReported === true;
    if (isDefaultSelfReportedFallback) {
      showSelfReported = true;
      if (toggle) toggle.checked = true;
    }
    if (badge) {
      if (isDefaultSelfReportedFallback) {
        badge.textContent = "Self-reported fallback (no RAM-watch / native scorer)";
      } else {
        badge.textContent = showSelfReported ? "Verified + Unverified" : "Verified";
      }
    }

    const boardsList =
      Array.isArray(body.boards) && body.boards.length
        ? body.boards
        : listBoardSpecs(scope, { systemId: activeSystem?.systemId });
    if (select && boardsList.length) {
      select.replaceChildren();
      for (const b of boardsList) {
        const opt = document.createElement("option");
        opt.value = b.boardId;
        opt.textContent = `${b.label || b.boardId} (${b.direction === "asc" ? "ASC" : "DESC"})`;
        if (b.boardId === selectedBoard) opt.selected = true;
        select.appendChild(opt);
      }
    }

    const boardSpec = body.boardSpec || boardsList.find((b) => b.boardId === selectedBoard) || null;
    const metricUnit = metricUnitFromKey(boardSpec?.metric || "points");

    const rawRows = Array.isArray(body.rows) ? body.rows : [];
    const selfRows = showSelfReported && Array.isArray(body.selfReportedRows) ? body.selfReportedRows : [];
    const verifiedRows = rawRows.filter(isStrictVerifiedSystemRow);

    const seenVerified = new Set();
    const verifiedCombined = [];
    for (const r of verifiedRows) {
      if (!r || typeof r !== "object") continue;
      const tierKey = normalizeVerificationTier(r.verificationTier, r.trust);
      const actor = r.playerId || r.displayName || r.name || r.player || "";
      const dedupKey = `${actor}:${r.score}:${r.runId || ""}:${tierKey}`;
      if (seenVerified.has(dedupKey)) continue;
      seenVerified.add(dedupKey);
      verifiedCombined.push({ row: r, forcedTier: null });
    }

    const seenSelf = new Set();
    const selfCombined = [];
    if (showSelfReported) {
      for (const r of selfRows) {
        if (!r || typeof r !== "object") continue;
        const actor = r.playerId || r.displayName || r.name || r.player || "";
        const dedupKey = `${actor}:${r.score}:${r.runId || ""}:self_reported`;
        if (seenSelf.has(dedupKey)) continue;
        seenSelf.add(dedupKey);
        selfCombined.push({ row: r, forcedTier: "self_reported" });
      }
    }

    mount.replaceChildren();
    if (isDefaultSelfReportedFallback) {
      const note = document.createElement("p");
      note.className = "dbg-muted leaderboard-fallback-badge";
      note.textContent = "Self-reported fallback (no RAM-watch / native scorer)";
      mount.appendChild(note);
    }

    if (!verifiedCombined.length && !selfCombined.length) {
      const empty = document.createElement("p");
      empty.className = "dbg-muted";
      empty.textContent = showSelfReported
        ? "No self-reported entries on this board yet."
        : "No verified scores on this board yet.";
      mount.appendChild(empty);
      return;
    }

    const formatRowDetails = (row) => {
      const stats = {
        ...(row.metrics && typeof row.metrics === "object" ? row.metrics : {}),
        ...(row.matchStats && typeof row.matchStats === "object" ? row.matchStats : {}),
      };
      const detailParts = [];
      if (Number.isFinite(stats.wins) || Number.isFinite(stats.losses) || Number.isFinite(stats.draws)) {
        const w = Number.isFinite(stats.wins) ? stats.wins : 0;
        const l = Number.isFinite(stats.losses) ? stats.losses : 0;
        const d = Number.isFinite(stats.draws) ? stats.draws : 0;
        detailParts.push(`${w}W-${l}L-${d}D`);
      }
      if (Number.isFinite(stats.elo) && boardSpec?.metric !== "elo") {
        detailParts.push(`Elo ${Math.round(stats.elo)}`);
      }
      if (
        Number.isFinite(stats.kills) &&
        stats.kills >= 0 &&
        Number.isFinite(stats.deaths) &&
        stats.deaths >= 0 &&
        (stats.assists === undefined || (Number.isFinite(stats.assists) && stats.assists >= 0))
      ) {
        const a = Number.isFinite(stats.assists) ? stats.assists : 0;
        detailParts.push(`${stats.kills}/${stats.deaths}/${a} (KDA ${computeKda(stats.kills, stats.deaths, a).toFixed(2)})`);
      }
      if (Number.isFinite(stats.laps) && stats.laps > 0) {
        detailParts.push(`${stats.laps} ${stats.laps === 1 ? "lap" : "laps"}`);
      }
      if (Number.isFinite(stats.bestLapMs) && stats.bestLapMs > 0) {
        detailParts.push(`Best lap ${formatMetricValue(stats.bestLapMs, { unit: "ms" })}`);
      }
      if (Array.isArray(stats.splitsMs) && stats.splitsMs.length > 0) {
        const formattedSplits = stats.splitsMs
          .filter((s) => Number.isFinite(s) && s > 0)
          .slice(0, 8)
          .map((s) => formatMetricValue(s, { unit: "ms" }));
        if (formattedSplits.length > 0) {
          detailParts.push(`Splits ${formattedSplits.join(" / ")}`);
        }
      }
      if (stats.level !== undefined && stats.level !== null && stats.level !== "") {
        detailParts.push(`Lv ${stats.level}`);
      } else if (typeof stats.levelName === "string" && stats.levelName.trim()) {
        detailParts.push(`Lv ${stats.levelName.trim()}`);
      }
      if (Number.isFinite(stats.completionPct) && boardSpec?.metric !== "completionPct") {
        detailParts.push(`${Math.round(stats.completionPct * 10) / 10}%`);
      }
      return detailParts.length > 0 ? ` · ${detailParts.join(" · ")}` : "";
    };

    const appendRowsToTbody = (tbody, entries, groupName) => {
      entries.slice(0, 25).forEach(({ row, forcedTier }, idx) => {
        const tr = document.createElement("tr");
        tr.setAttribute("data-row-group", groupName);
        const tdRank = document.createElement("td");
        tdRank.textContent = String(row.rank ?? idx + 1);
        const tdName = document.createElement("td");
        tdName.textContent = systemPlayerName(row);
        const tdVal = document.createElement("td");
        const valText = formatMetricValue(row.score, { unit: metricUnit });
        tdVal.textContent = `${valText}${formatRowDetails(row)}`;
        const tdTier = document.createElement("td");
        const tierSpan = document.createElement("span");
        tierSpan.className = "tier-badge";
        const tierKey = forcedTier || normalizeVerificationTier(row.verificationTier, row.trust);
        tierSpan.setAttribute("data-verification-tier", tierKey);
        tierSpan.textContent = Object.hasOwn(SYSTEM_VERIFICATION_TIER_LABELS, tierKey)
          ? SYSTEM_VERIFICATION_TIER_LABELS[tierKey]
          : tierKey;
        tdTier.appendChild(tierSpan);
        tr.appendChild(tdRank);
        tr.appendChild(tdName);
        tr.appendChild(tdVal);
        tr.appendChild(tdTier);
        tbody.appendChild(tr);
      });
    };

    const table = document.createElement("table");
    table.className = "leaderboard-table";
    const thead = document.createElement("thead");
    const hr = document.createElement("tr");
    for (const h of ["#", "Player", "Value", "Tier"]) {
      const th = document.createElement("th");
      th.textContent = h;
      hr.appendChild(th);
    }
    thead.appendChild(hr);
    table.appendChild(thead);

    if (verifiedCombined.length > 0) {
      const tbodyVerified = document.createElement("tbody");
      tbodyVerified.setAttribute("data-group", "verified");
      appendRowsToTbody(tbodyVerified, verifiedCombined, "verified");
      table.appendChild(tbodyVerified);
    }
    if (selfCombined.length > 0) {
      const tbodySelf = document.createElement("tbody");
      tbodySelf.setAttribute("data-group", "self_reported");
      appendRowsToTbody(tbodySelf, selfCombined, "self_reported");
      table.appendChild(tbodySelf);
    }
    mount.appendChild(table);
  } catch (err) {
    if (signal?.aborted) return;
    mount.replaceChildren();
    const errP = document.createElement("p");
    errP.className = "dbg-muted";
    errP.textContent = `Failed to load leaderboard: ${err instanceof Error ? err.message : "network error"}`;
    mount.appendChild(errP);
  }
}

async function fetchAllPublishedCartridges(fetchImpl = fetch) {
  const load = async () => {
    try {
      const resp = await fetchImpl("/try/store/api?kind=cartridge");
      if (resp && resp.ok) {
        return extractPublishedCartridgesFromStore(await resp.json(), null);
      }
      const fallback = await fetchImpl("/try/store/api");
      if (fallback && fallback.ok) {
        return extractPublishedCartridgesFromStore(await fallback.json(), null);
      }
      return [];
    } catch {
      return [];
    }
  };
  if (fetchImpl === fetch) {
    if (!allPublishedCartsPromise) allPublishedCartsPromise = load();
    return allPublishedCartsPromise;
  }
  return load();
}

async function ensureGlobalCatalogLoaded() {
  const [vendoredAll, rocApps, publishedAll] = await Promise.all([
    fetchVendoredCartridges(null),
    fetchRocAppsCatalog(),
    fetchAllPublishedCartridges(),
  ]);
  activeCatalogState.vendoredAll = vendoredAll;
  activeCatalogState.rocApps = rocApps;
  activeCatalogState.publishedAll = publishedAll;
  updateCatalogScopeTabs();
  rerenderActiveCartridgeCatalog();
}

function updateCatalogScopeTabs() {
  const bar = $("catalog-scope-bar");
  if (!bar) return;
  const currentCount = mergeAndFilterCartridges({
    builtIn: activeCatalogState.builtIn,
    published: activeCatalogState.published,
    vendored: activeCatalogState.vendored,
    query: "",
  }).length;
  const rocCount = Array.isArray(activeCatalogState.rocApps) ? activeCatalogState.rocApps.length : 0;
  const cartCount = Array.isArray(activeCatalogState.vendoredAll) && activeCatalogState.vendoredAll.length > 0
    ? activeCatalogState.vendoredAll.length
    : activeCatalogState.vendored.length;
  const pubCount = Array.isArray(activeCatalogState.publishedAll) && activeCatalogState.publishedAll.length > 0
    ? activeCatalogState.publishedAll.length
    : activeCatalogState.published.length;
  const allCount = rocCount + cartCount + activeCatalogState.builtIn.length;

  const labels = {
    all: allCount > 0 ? `All (${allCount})` : "All",
    current: `Current System (${currentCount})`,
    roc: rocCount > 0 ? `Roc Apps (${rocCount})` : "Roc Apps",
    cartridges: cartCount > 0 ? `Cartridges (${cartCount})` : "Cartridges",
    published: `Published (${pubCount})`,
  };
  for (const btn of bar.querySelectorAll("[data-catalog-scope]")) {
    const scope = btn.getAttribute("data-catalog-scope");
    btn.setAttribute("aria-selected", String(scope === catalogScope));
    if (scope && labels[scope]) {
      btn.textContent = labels[scope];
    }
  }
}

async function loadRocApp(entry, framingParams = null) {
  if (!entry || !entry.isRocApp || !entry.wasmUrl) return;
  stopRunLoop();
  vmAudio.reset();
  vmAudio.suspend();
  debuggerController.resetForSystem();
  pressedKeys.clear();
  keyboardPressedKeys.clear();
  controllerPad?.setPressedKeys(keyboardPressedKeys);
  const seq = (switchSeq += 1);
  const loadId = (activeLoadSeq += 1);
  const loadStart = performance.now();

  if (activeAdapter) {
    try {
      activeAdapter.pause?.();
      activeAdapter.eject?.();
      activeAdapter.dispose?.();
    } catch {
      // ignore teardown errors
    }
  }

  const rocSys = {
    systemId: "roc",
    profileId: "roc-web-wasm",
    displayName: entry.title || entry.appId,
    status: "active",
    runtimeKind: "id-roc-platform",
    rocAppPlatform: true,
    license: { spdx: entry.spdx || "MIT OR Apache-2.0" },
    capabilities: {
      display: "text-stream",
      stepMode: "frame",
      input: ["gamepad-2", "keyboard"],
      save: true,
    },
    limits: { width: 80, height: 24, targetHz: 10 },
    compatibility: {
      tier: "id-roc-catalog",
      upstreamName: "ID WebAssembly App",
      guestFormat: "roc-web-wasm (.wasm)",
      scope: "Packaged ID app running in embedded /try/system/ stage.",
    },
  };

  activeSystem = rocSys;
  activeCartEntry = entry;
  activeCartDigest = entry.sha256 || null;
  activeCartBytes = null;
  activeWatchDescriptor = null;
  supportMode = "supported";
  degradedReason = null;

  document.title = `${entry.title} — Cartridge Machine Console`;
  const heading = $("system-heading");
  if (heading) heading.textContent = entry.title || entry.appId;
  const sub = $("system-subtitle");
  if (sub) sub.textContent = `roc-web-wasm · ${entry.appId} · ${entry.category || "app"} · ${entry.spdx || "MIT OR Apache-2.0"}`;
  const textForm = $("text-input-form");
  if (textForm) textForm.hidden = true;
  updateActiveAppBanner(entry);
  controllerPad?.setSystem(rocSys);
  updateStepInstrButtonState(rocSys);
  setStatus(`Loading Roc app ${entry.title}…`, "supported");

  try {
    const [wasmResp, runtimeMod] = await Promise.all([
      fetch(entry.wasmUrl),
      import("/try/player/runtime.mjs"),
    ]);
    if (seq !== switchSeq || loadId !== activeLoadSeq) return;
    if (!wasmResp.ok) {
      throw new Error(`Roc app WASM ${entry.wasmUrl} returned HTTP ${wasmResp.status}`);
    }
    const wasmBytes = new Uint8Array(await wasmResp.arrayBuffer());
    const adapter = createRocAppAdapter({ appEntry: entry, WebWasmAppClass: runtimeMod.WebWasmApp });
    rawActiveAdapter = adapter;
    activeAdapter = adapter;
    const loadRes = await adapter.load(wasmBytes);
    if (seq !== switchSeq || loadId !== activeLoadSeq) return;
    if (!loadRes || loadRes.ok === false) {
      throw new Error(loadRes?.reason || loadRes?.code || "failed to instantiate Roc app");
    }
    activeCartBytes = wasmBytes;
    activeCartDigest = loadRes.digest || entry.sha256 || null;
    lastColdLaunchMs = performance.now() - loadStart;
    renderFrameToDom();
    setStatus(`Running Roc app ${entry.title} (${entry.appId}).`, "supported");
    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshPersonalBestUi();
    refreshDebuggerPanel(true);
    void triggerFirstLoadNoticeForCurrentLoad();
    startRunLoop();
  } catch (err) {
    if (seq !== switchSeq || loadId !== activeLoadSeq) return;
    supportMode = "degraded";
    degradedReason = err instanceof Error ? err.message : "Roc app load failed";
    setStatus(`Failed to load Roc app ${entry.title}: ${degradedReason}`, "degraded");
    renderDiagnostics();
    refreshDebuggerPanel(true);
  }
}

export function matchesChip8Profile(entry, profileId) {
  if (!getChip8Profile(profileId) || entry?.systemId !== profileId) return false;
  // External catalogs may use systemId as their single profile declaration.
  return entry.profileId === profileId ||
    (entry.profileId == null && (entry.isPublished === true || entry.isVendored === true));
}

export function chip8FrameBudget(entry, profile) {
  return Number.isInteger(entry.tickrate) && entry.tickrate > 0
    ? Math.min(entry.tickrate, 1000)
    : profile.defaultTickrate;
}

function renderChip8Deck(sys, entries, framingParams, onLoadEntry) {
  const deck = $("chip8-deck");
  if (!deck) return;
  const profile = getChip8Profile(sys?.profileId);
  const options = profile && catalogScope === "current"
    ? entries.filter((entry) => matchesChip8Profile(entry, profile.id) &&
        SHA256_RE.test(entry.sha256) && canLoadCartridgeEntry(entry, sys.systemId))
    : [];
  deck.hidden = options.length === 0;
  if (deck.hidden) return;

  const select = $("chip8-choice");
  const selected = select.value || activeCartEntry?.cartridgeId;
  select.replaceChildren();
  for (const entry of options) {
    const option = document.createElement("option");
    option.value = entry.cartridgeId;
    option.textContent = entry.title;
    select.appendChild(option);
  }
  const highlight = (index) => {
    select.selectedIndex = (index + options.length) % options.length;
    const entry = options[select.selectedIndex];
    const rate = chip8FrameBudget(entry, profile);
    const controls = entry.keyMap?.touchInputMode;
    $("chip8-preview").textContent = [
      profile.label,
      entry.creator || entry.author,
      entry.spdx,
      entry.description,
      "4×4 hex keypad" + (controls && controls !== "none" ? ` (${controls})` : ""),
      `${rate} instructions/frame` + (entry.tickrate > rate ? " (capped)" : ""),
      `SHA-256 ${entry.sha256.slice(0, 12)}…`,
    ].filter(Boolean).join(" · ");
  };
  highlight(Math.max(0, options.findIndex((entry) => entry.cartridgeId === selected)));
  select.onchange = () => highlight(select.selectedIndex);
  $("chip8-prev").onclick = () => highlight(select.selectedIndex - 1);
  $("chip8-next").onclick = () => highlight(select.selectedIndex + 1);
  $("chip8-insert").onclick = () => {
    const entry = options[select.selectedIndex];
    if (!entry || !onLoadEntry || sys !== activeSystem) return;
    history.pushState(null, "", appendFraming(buildChip8DeepLink(entry, 64), framingParams));
    void onLoadEntry(entry);
  };
}

function clearConsoleKeys() {
  controllerPad?.releaseAll?.();
  pressedKeys.clear();
  keyboardPressedKeys.clear();
  controllerPad?.setPressedKeys(keyboardPressedKeys);
}

// The new recorder wraps the same VM. Publish it only after a successful
// load, and checkpoint the outgoing image under its original profile/digest.
function retainChip8Session() {
  const previous = activeAdapter;
  const descriptor = activeWatchDescriptor;
  let snapshot = null;
  if (activeCartBytes && !activeCartEntry?.isLocal) {
    snapshot = previous?.snapshot?.();
  }
  return {
    commit() {
      clearConsoleKeys();
      if (snapshot?.ok && snapshot.envelope) saveStore.put(snapshot.envelope);
    },
    restore() {
      activeAdapter = previous;
      activeWatchDescriptor = descriptor;
    },
  };
}

function renderCartridgeList(sys, entries, framingParams, onLoadEntry, totalCount = null) {
  const listEl = $("cartridge-list");
  const countEl = $("cartridge-count");
  const loadMoreBtn = $("btn-load-more-catalog");
  if (!listEl) return;
  renderChip8Deck(sys, entries, framingParams, onLoadEntry);
  listEl.replaceChildren();

  const page = paginateCatalogItems(entries, catalogDisplayLimit);
  const visibleEntries = page.visible;

  if (countEl) {
    const total = Number.isInteger(totalCount) ? totalCount : page.total;
    countEl.textContent =
      page.hasMore
        ? `Showing ${page.shown} of ${page.total} items`
        : page.total === total
          ? `${page.total} items`
          : `${page.total} of ${total} items`;
  }

  if (loadMoreBtn) {
    if (page.hasMore) {
      loadMoreBtn.hidden = false;
      loadMoreBtn.textContent = `Load more (${page.remaining} remaining)`;
    } else {
      loadMoreBtn.hidden = true;
    }
  }

  if (!visibleEntries.length) {
    const li = document.createElement("li");
    li.className = "cart-item";
    li.textContent = "No matching apps or cartridges found.";
    listEl.appendChild(li);
    return;
  }

  for (const entry of visibleEntries) {
    const li = document.createElement("li");
    li.className = "cart-item";

    const meta = document.createElement("div");
    meta.className = "cart-meta";

    const label = document.createElement("span");
    label.textContent = entry.isRocApp
      ? `${entry.title} (${entry.appId})`
      : `${entry.title} (${entry.cartridgeId})`;
    meta.appendChild(label);

    const kindBadge = document.createElement("span");
    kindBadge.className = "cart-badge";
    const badgeKind = entry.isRocApp
      ? "roc-app"
      : entry.isPublished
        ? "published"
        : entry.isVendored
          ? "vendored"
          : "builtin";
    kindBadge.setAttribute("data-kind", badgeKind);
    kindBadge.textContent =
      badgeKind === "roc-app"
        ? "Roc App"
        : badgeKind === "published"
          ? "Published"
          : badgeKind === "vendored"
            ? "Vendored"
            : "Built-in";
    meta.appendChild(kindBadge);

    if (entry.systemId && !entry.isRocApp && catalogScope !== "current") {
      const sysBadge = document.createElement("span");
      sysBadge.className = "cart-badge";
      sysBadge.textContent = entry.systemId.toUpperCase();
      meta.appendChild(sysBadge);
    }

    if (entry.spdx) {
      const spdxBadge = document.createElement("span");
      spdxBadge.className = "cart-badge";
      spdxBadge.textContent = entry.spdx;
      meta.appendChild(spdxBadge);
    }

    const safeUpstream = sanitizeCommitPinnedUrl(entry.upstreamUrl);
    const safeVendor = sanitizeCommitPinnedUrl(entry.vendorUrl);
    if (safeUpstream || safeVendor) {
      const linksStack = document.createElement("div");
      linksStack.className = "cart-links-stack";
      if (safeUpstream) {
        const srcLink = document.createElement("a");
        srcLink.className = "cart-source-link";
        srcLink.setAttribute("href", safeUpstream);
        srcLink.setAttribute("target", "_blank");
        srcLink.setAttribute("rel", "noopener noreferrer");
        srcLink.textContent = "Source";
        linksStack.appendChild(srcLink);
      }
      if (safeVendor) {
        const vendorLink = document.createElement("a");
        vendorLink.className = "cart-vendor-link";
        vendorLink.setAttribute("href", safeVendor);
        vendorLink.setAttribute("target", "_blank");
        vendorLink.setAttribute("rel", "noopener noreferrer");
        vendorLink.textContent = "Vendor Mirror";
        linksStack.appendChild(vendorLink);
      }
      meta.appendChild(linksStack);
    }

    li.appendChild(meta);

    const actions = document.createElement("div");
    actions.className = "cart-actions";

    const entrySysId = entry.systemId || sys?.systemId || "wasm4";
    const slug = entry.slug || extractCartridgeSlug(entry.cartridgeId);
    const shaPrefix = typeof entry.sha256 === "string" && entry.sha256.length >= 8
      ? entry.sha256.slice(0, 12)
      : null;

    if (entry.isRocApp) {
      const playerLink = document.createElement("a");
      playerLink.className = "cart-app-link";
      playerLink.setAttribute("href", entry.playerUrl || `/try/player/?app=${encodeURIComponent(entry.appId)}`);
      playerLink.textContent = "Open in Full Player →";
      actions.appendChild(playerLink);

      const loadBtn = document.createElement("button");
      loadBtn.type = "button";
      loadBtn.textContent = "Load";
      loadBtn.addEventListener("click", () => {
        const appRoute = `/try/system/?app=${encodeURIComponent(entry.appId)}`;
        history.pushState(null, "", appRoute);
        void loadRocApp(entry, framingParams);
      });
      actions.appendChild(loadBtn);
    } else {
      const deepLink = appendFraming(buildCartRoute(entrySysId, slug, shaPrefix), framingParams);

      if (entry.isPublished && entry.appId) {
        const safeAppHref = sanitizeSameOriginAppUrl(entry.appUrl, entry.appId);
        if (safeAppHref) {
          const appLink = document.createElement("a");
          appLink.className = "cart-app-link";
          appLink.setAttribute("href", safeAppHref);
          appLink.textContent = "Go to App →";
          actions.appendChild(appLink);
        }
      }

      const canLoad = canLoadCartridgeEntry(entry, entrySysId);
      const triggerLoad = () => {
        history.pushState(null, "", deepLink);
        if (entrySysId !== activeSystem?.systemId && defaultRegistry.has(entrySysId)) {
          void activateSystem(entrySysId, slug, shaPrefix, framingParams, entry.appId || null);
        } else if (onLoadEntry && canLoad) {
          void onLoadEntry(entry);
        }
      };

      const a = document.createElement("a");
      a.className = "cart-link";
      a.setAttribute("href", deepLink);
      a.textContent = "Deep Link";
      a.addEventListener("click", (ev) => {
        if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey || ev.button !== 0) return;
        ev.preventDefault();
        if (canLoad) triggerLoad();
      });
      actions.appendChild(a);

      if (canLoad) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.textContent = "Load";
        btn.addEventListener("click", triggerLoad);
        actions.appendChild(btn);
      }
    }

    li.appendChild(actions);
    listEl.appendChild(li);
  }
}

function rerenderActiveCartridgeCatalog() {
  if (!activeCatalogState.sys && catalogScope === "current") return;
  const searchInput = $("cartridge-search");
  const query = searchInput ? searchInput.value : "";
  const allScopeItems = filterUnifiedCatalog({
    scope: catalogScope,
    systemId: activeCatalogState.sys?.systemId || null,
    builtIn: activeCatalogState.builtIn,
    published: activeCatalogState.published,
    vendored: activeCatalogState.vendored,
    vendoredAll: activeCatalogState.vendoredAll,
    rocApps: activeCatalogState.rocApps,
    publishedAll: activeCatalogState.publishedAll,
    query: "",
  });
  const filtered = query
    ? filterUnifiedCatalog({
        scope: catalogScope,
        systemId: activeCatalogState.sys?.systemId || null,
        builtIn: activeCatalogState.builtIn,
        published: activeCatalogState.published,
        vendored: activeCatalogState.vendored,
        vendoredAll: activeCatalogState.vendoredAll,
        rocApps: activeCatalogState.rocApps,
        publishedAll: activeCatalogState.publishedAll,
        query,
      })
    : allScopeItems;
  renderCartridgeList(
    activeCatalogState.sys,
    filtered,
    activeCatalogState.framingParams,
    activeCatalogState.onLoadEntry,
    allScopeItems.length,
  );
}

async function loadLocalFile(bytes, filename) {
  if (!activeSystem || !rawActiveAdapter) {
    setStatus("Console adapter is not ready yet.", "degraded");
    return;
  }
  if (CHIP8_SYSTEMS.has(activeSystem.systemId) && supportMode === "degraded" && degradedReason?.includes("chip8-web.wasm")) {
    setStatus(`Cannot load local CHIP-8 file in degraded preview: ${degradedReason}`, "degraded");
    return;
  }
  stopRunLoop();
  vmAudio.reset();
  vmAudio.suspend();
  debuggerController.clearHit();
  const loadId = (activeLoadSeq += 1);
  const loadStart = performance.now();

  const localDigest = sha256Hex(bytes);
  const localSlug = sanitizeLocalFilenameToSlug(filename);
  const previous = CHIP8_SYSTEMS.has(activeSystem.systemId) ? retainChip8Session() : null;
  if (previous) activeAdapter?.pause?.();
  wrapAdapterForCartridge(rawActiveAdapter, {
    sys: activeSystem,
    entry: {
      slug: localSlug,
      cartridgeId: `${activeSystem.systemId}/${localSlug}`,
    },
    romSha256: localDigest,
    coreWasmSha256: activeCoreWasmSha256,
  });

  const res = await loadLocalCartridgeWithAdapter({
    adapter: activeAdapter,
    bytes,
    filename,
    sys: activeSystem,
  });
  if (loadId !== activeLoadSeq) return;
  if (!res.ok) {
    previous?.restore();
    if (!previous || !activeCartBytes) {
      supportMode = "degraded";
      degradedReason = `local upload failed: ${res.reason}`;
    }
    setStatus(`Local cartridge rejected: ${res.reason}`, "degraded");
    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshDebuggerPanel(true);
    return;
  }

  previous?.commit();
  const tGuest0 = performance.now();
  if (CHIP8_SYSTEMS.has(activeSystem.systemId)) {
    if (activeSystem.systemId === "superchip" && bytes.byteLength <= 128 && typeof activeAdapter.step === "function") {
      activeAdapter.step(10);
    } else {
      activeAdapter.runFrame({ force: true });
    }
  } else {
    let frameRes = activeAdapter.runFrame();
    if (frameRes && frameRes.ok === true && frameRes.completed === false) {
      activeAdapter.runFrame();
    }
  }
  lastGuestMs = performance.now() - tGuest0;
  lastColdLaunchMs = performance.now() - loadStart;

  activeCartEntry = res.entry;
  activeCartDigest = res.digest;
  activeCartBytes = bytes instanceof Uint8Array ? bytes.slice() : new Uint8Array(bytes);
  supportMode = "supported";
  degradedReason = null;

  updateActiveAppBanner(activeCartEntry);
  renderFrameToDom();
  lastFrameMs = (lastGuestMs || 0) + (lastRenderMs || 0);
  setStatus(
    `Loaded local cartridge ${res.entry.title} (SHA-256 ${res.digest.slice(0, 12)}…) on ${activeSystem.displayName}.`,
    "supported",
  );
  renderDiagnostics();
  refreshReplayAndWatchUi();
  refreshPersonalBestUi();
  refreshDebuggerPanel(true);
  void triggerFirstLoadNoticeForCurrentLoad();
  if (activeSystem?.capabilities?.stepMode !== "turn") {
    startRunLoop();
  }
}

async function tryInitChip8Host() {
  try {
    const resp = await fetch("/try/player/apps/chip8-web.wasm");
    if (!resp.ok) {
      return {
        ok: false,
        reason: `chip8-web.wasm unavailable (HTTP ${resp.status}) in static preview`,
      };
    }
    const wasmBytes = new Uint8Array(await resp.arrayBuffer());
    const runtimeMod = await import("/try/player/runtime.mjs");
    const app = await runtimeMod.WebWasmApp.instantiate(wasmBytes, 1n);
    const host = {
      executionTier: "roc-wasm",
      dispatch(cmd) {
        app.update(1, cmd);
        return app.records();
      },
      records: () => app.records(),
      snapshot: () => app.snapshot(),
      restore: (snap) => app.restore(snap),
      view: () => app.view(),
    };
    return { ok: true, host };
  } catch (err) {
    return {
      ok: false,
      reason: err instanceof Error ? err.message : "chip8-web.wasm unavailable",
    };
  }
}

async function activateChip8Family(sys, requestedSlug, requestedShaPrefix, framingParams, seq, requestedAppId = null) {
  const tStart = performance.now();
  const mod = await importAdapterModule(sys);
  let allArchiveCarts = [];
  try {
    const resp = await fetch("/try/platforms/notices/chip8-archive.json");
    if (resp.ok) {
      const json = await resp.json();
      if (Array.isArray(json.cartridges)) {
        allArchiveCarts = json.cartridges.map((c) => ({
          ...c,
          slug: extractCartridgeSlug(c.cartridgeId),
          url: resolveChip8RomUrl(c),
          ...(typeof c.enableTelemetry === "boolean"
            ? { enableTelemetry: c.enableTelemetry }
            : c.quirks?.idTelemetryV1 === true
              ? { enableTelemetry: true }
              : {}),
        }));
      }
    }
  } catch {
    allArchiveCarts = [];
  }

  let smokeEntry = null;
  try {
    const mResp = await fetch("/try/platforms/fixtures/chip8/manifest.json");
    if (mResp.ok) {
      const parsed = await mResp.json();
      if (Array.isArray(parsed)) {
        const match = parsed.find((e) => e && e.systemId === sys.systemId);
        if (match) {
          smokeEntry = {
            ...match,
            slug: extractCartridgeSlug(match.cartridgeId),
            url: resolveChip8RomUrl(match),
            ...(typeof match.enableTelemetry === "boolean"
              ? { enableTelemetry: match.enableTelemetry }
              : match.quirks?.idTelemetryV1 === true
                ? { enableTelemetry: true }
                : {}),
          };
        }
      }
    }
  } catch {
    smokeEntry = null;
  }
  if (!smokeEntry && CHIP8_SMOKE_FIXTURES[sys.systemId]) {
    smokeEntry = { ...CHIP8_SMOKE_FIXTURES[sys.systemId] };
  }

  if (seq !== switchSeq) return;

  const hostRes = await tryInitChip8Host();
  if (seq !== switchSeq) return;

  let coreOpts = null;
  if (!hostRes.ok) {
    try {
      coreOpts = await fetchCoreBytes(sys.systemId);
    } catch {
      coreOpts = null;
    }
    if (seq !== switchSeq) return;
  }

  const hasBackend = hostRes.ok || Boolean(coreOpts?.coreWasmBytes);
  activeCoreWasmSha256 = coreOpts?.coreWasmBytes ? sha256Hex(coreOpts.coreWasmBytes) : null;
  const profileSpec = getChip8Profile(sys.profileId);
  if (!profileSpec?.supported || sys.systemId !== profileSpec.id) {
    throw new Error(`Unsupported CHIP-8 cabinet profile '${sys.profileId}'.`);
  }
  const adapter = hostRes.ok
    ? mod.createAdapter({
        profileId: profileSpec.id,
        host: hostRes.host,
        executionTier: "roc-wasm",
      })
    : coreOpts?.coreWasmBytes
      ? mod.createAdapter({
          profileId: profileSpec.id,
          coreWasmBytes: coreOpts.coreWasmBytes,
        })
      : mod.createAdapter({
          profileId: profileSpec.id,
          host: null,
          executionTier: "degraded-preview",
        });
  rawActiveAdapter = adapter;
  activeAdapter = adapter;

  const [publishedCarts, vendoredCarts] = await Promise.all([
    fetchPublishedCartridges(sys.systemId, requestedAppId),
    fetchVendoredCartridges(sys.systemId),
  ]);
  if (seq !== switchSeq) return;

  // Keep the complete family visible in All. A cabinet only inserts images
  // published for its own immutable profile, including on direct links.
  const builtInCatalogCarts = smokeEntry ? [smokeEntry, ...allArchiveCarts] : allArchiveCarts;
  const allCatalogCarts = mergeAndFilterCartridges({
    builtIn: builtInCatalogCarts,
    published: publishedCarts,
    vendored: vendoredCarts,
    query: "",
  }).filter((entry) => matchesChip8Profile(entry, profileSpec.id));
  let matchedByAppId = null;
  if (requestedAppId) {
    matchedByAppId = allCatalogCarts.find((c) => c && c.appId === requestedAppId) || null;
  }
  const { matched: slugMatched, displayedCarts, notFound: slugNotFound } = selectChip8CatalogEntry(
    allCatalogCarts,
    matchedByAppId ? null : requestedSlug,
    allCatalogCarts.length || 12,
  );
  const matched = requestedAppId ? matchedByAppId : slugMatched;
  const notFound = requestedAppId ? !matchedByAppId : slugNotFound;

  const loadChip8Cart = async (entry, expectedShaPrefix = null) => {
    if (seq !== switchSeq) return;
    if (!matchesChip8Profile(entry, sys.profileId)) {
      setStatus(`Select the ${entry.profileId || entry.systemId} cabinet to insert ${entry.title}.`, "degraded");
      return;
    }
    stopRunLoop();
    activeAdapter?.pause?.();
    vmAudio.reset();
    vmAudio.suspend();
    const loadId = (activeLoadSeq += 1);
    const loadStart = performance.now();

    if (!hasBackend) {
      activeCartEntry = entry;
      activeCartDigest =
        typeof entry?.sha256 === "string" && SHA256_RE.test(entry.sha256.toLowerCase())
          ? entry.sha256.toLowerCase()
          : null;
      supportMode = "degraded";
      degradedReason = hostRes.reason;
      setStatus(
        `Selected ${entry.title} (${entry.spdx}) — degraded preview (open /try/player/?app=chip8 for Roc debugger).`,
        "degraded",
      );
      renderDiagnostics();
      refreshReplayAndWatchUi();
      refreshPersonalBestUi();
      void triggerFirstLoadNoticeForCurrentLoad();
      return;
    }

    const isPublishedStoreCart =
      (entry.source === "published" || entry.isPublished === true) &&
      !entry.url &&
      typeof entry.appId === "string" &&
      entry.appId.trim().length > 0;

    let romEntry = entry;
    if (!isPublishedStoreCart) {
      const romUrl = resolveChip8RomUrl(entry);
      if (romUrl) {
        romEntry = { ...entry, url: romUrl };
      } else if (!entry.proxyUrl && !entry.rawUrl && !entry.url) {
        supportMode = "degraded";
        degradedReason = `no ROM path configured for '${entry.cartridgeId}'`;
        setStatus(degradedReason, "degraded");
        renderDiagnostics();
        return;
      }
    }

    let romBytes;
    try {
      romBytes = await fetchCartridgeBytes(romEntry);
    } catch (err) {
      if (seq !== switchSeq || loadId !== activeLoadSeq) return;
      supportMode = "degraded";
      degradedReason = err?.message || `failed to fetch CHIP-8 ROM '${entry.cartridgeId}'`;
      setStatus(
        err?.status
          ? `Failed to fetch CHIP-8 ROM ${entry.title}: HTTP ${err.status}`
          : degradedReason,
        "degraded",
      );
      renderFrameToDom();
      renderDiagnostics();
      return;
    }
    if (seq !== switchSeq || loadId !== activeLoadSeq) return;

    const val = adapter.validate(romBytes, {
      cartId: entry.cartridgeId,
      profileId: sys.profileId,
    });
    if (!val || val.ok === false) {
      supportMode = "degraded";
      degradedReason = `validate failed: ${val?.code || "invalid_rom"}`;
      setStatus(`ROM validation failed: ${val?.reason || val?.code || "invalid_rom"}`, "degraded");
      renderFrameToDom();
      renderDiagnostics();
      return;
    }

    const rawValDigest =
      typeof val.digest === "string" && SHA256_RE.test(val.digest.toLowerCase())
        ? val.digest.toLowerCase()
        : null;
    const bytesDigest = sha256Hex(romBytes);
    const validatedDigest = rawValDigest
      ? rawValDigest === bytesDigest
        ? rawValDigest
        : null
      : bytesDigest;
    const pinCheck = verifyPinnedEntrySha256(entry, validatedDigest, expectedShaPrefix);
    if (!pinCheck.ok) {
      supportMode = "degraded";
      degradedReason = pinCheck.reason;
      setStatus(degradedReason, "degraded");
      renderFrameToDom();
      renderDiagnostics();
      return;
    }

    const previous = retainChip8Session();
    const recorded = wrapAdapterForCartridge(adapter, {
      sys,
      entry,
      romSha256: validatedDigest || bytesDigest,
      coreWasmSha256: activeCoreWasmSha256,
    });
    const loadRes = recorded.load(romBytes, {
      cartId: entry.cartridgeId,
      profileId: sys.profileId,
      tickrate: chip8FrameBudget(entry, profileSpec),
    });
    if (seq !== switchSeq || loadId !== activeLoadSeq) return;
    if (!loadRes || loadRes.ok === false) {
      previous.restore();
      supportMode = "degraded";
      degradedReason = `load failed: ${loadRes?.code || "load_failed"}`;
      setStatus(`ROM load failed: ${loadRes?.reason || loadRes?.code || "load_failed"}`, "degraded");
      renderFrameToDom();
      renderDiagnostics();
      return;
    }

    previous.commit();
    const tGuest0 = performance.now();
    if (sys.systemId === "superchip" && romBytes.byteLength <= 128 && typeof recorded.step === "function") {
      recorded.step(10);
    } else {
      recorded.runFrame({ force: true });
    }
    lastGuestMs = performance.now() - tGuest0;
    lastColdLaunchMs = performance.now() - loadStart;

    activeCartEntry = entry;
    activeCartBytes = romBytes instanceof Uint8Array ? romBytes.slice() : new Uint8Array(romBytes);
    const loadedDigest =
      typeof loadRes.digest === "string" && SHA256_RE.test(loadRes.digest.toLowerCase())
        ? loadRes.digest.toLowerCase()
        : null;
    const manifestDigest =
      typeof entry.sha256 === "string" && SHA256_RE.test(entry.sha256.toLowerCase())
        ? entry.sha256.toLowerCase()
        : null;
    activeCartDigest = loadedDigest || validatedDigest || manifestDigest || null;
    supportMode = "supported";
    degradedReason = null;

    updateActiveAppBanner(activeCartEntry);
    renderFrameToDom();
    lastFrameMs = (lastGuestMs || 0) + (lastRenderMs || 0);
    setStatus(
      `Loaded ${entry.title} (${entry.spdx}) on ${sys.displayName} (${profileSpec.width}x${profileSpec.height}).`,
      "supported",
    );
    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshPersonalBestUi();
    refreshDebuggerPanel(true);
    void triggerFirstLoadNoticeForCurrentLoad();
    startRunLoop();
  };

  const onLoadChip8Entry = (entry) => loadChip8Cart(entry, entry?.sha256 || null);
  activeCatalogState = {
    ...activeCatalogState,
    sys,
    builtIn: builtInCatalogCarts,
    published: publishedCarts,
    vendored: vendoredCarts,
    framingParams,
    onLoadEntry: onLoadChip8Entry,
  };
  updateCatalogScopeTabs();
  rerenderActiveCartridgeCatalog();

  if (notFound) {
    activeCartEntry = null;
    activeCartDigest = null;
    supportMode = "degraded";
    const incompatible = allArchiveCarts.find((entry) => entry.slug === requestedSlug);
    degradedReason = incompatible
      ? `${incompatible.title} requires the ${incompatible.profileId} cabinet. Select it to play.`
      : `unknown cartridge slug '${requestedSlug}' for '${sys.systemId}'`;
    setStatus(degradedReason, "degraded");
    renderFrameToDom();
    renderDiagnostics();
    return;
  }

  if (requestedShaPrefix) {
    const shaCheck = verifyShaPrefix(matched?.sha256, requestedShaPrefix);
    if (!shaCheck.ok) {
      activeCartEntry = null;
      activeCartDigest = null;
      supportMode = "degraded";
      degradedReason = matched?.cartridgeId
        ? `deep-link sha256 '${requestedShaPrefix}' does not match '${matched.cartridgeId}'`
        : shaCheck.reason;
      setStatus(degradedReason, "degraded");
      renderFrameToDom();
      renderDiagnostics();
      return;
    }
  }

  if (!hasBackend) {
    activeCartEntry = matched;
    activeCartDigest =
      typeof matched?.sha256 === "string" && SHA256_RE.test(matched.sha256.toLowerCase())
        ? matched.sha256.toLowerCase()
        : null;
    supportMode = "degraded";
    degradedReason = hostRes.reason;
    setStatus(
      `${sys.displayName} degraded preview (${hostRes.reason}). Catalog (${displayedCarts.length} shown of ${allArchiveCarts.length || 76} CC0-1.0 cartridges), switcher, diagnostics, and notices remain active.`,
      "degraded",
    );
    renderFrameToDom();
    renderDiagnostics();
    return;
  }

  if (matched) {
    await loadChip8Cart(matched, requestedShaPrefix);
    if (seq !== switchSeq) return;
    if (supportMode === "supported") {
      lastColdLaunchMs = performance.now() - tStart;
      renderDiagnostics();
    }
  } else {
    supportMode = "degraded";
    degradedReason = "no bundled CHIP-8 fixture configured";
    setStatus(`${sys.displayName} ready (no default fixture configured).`, "degraded");
    renderFrameToDom();
    renderDiagnostics();
  }
}

async function activateStandardSystem(sys, requestedSlug, requestedShaPrefix, framingParams, seq, requestedAppId = null) {
  const tStart = performance.now();
  const dirName = sys.systemId === "gbc" ? "gb" : sys.systemId;
  const fixtureSpecs = FIXTURE_FILES[sys.systemId] || [];

  let manifestEntries = [];
  try {
    const mResp = await fetch(`/try/platforms/fixtures/${dirName}/manifest.json`);
    if (mResp.ok) {
      const parsed = await mResp.json();
      if (Array.isArray(parsed)) {
        manifestEntries = parsed.filter(
          (e) => e && e.quirks?.negativeFixture !== true && e.systemId === sys.systemId,
        );
      }
    }
  } catch {
    manifestEntries = [];
  }

  const builtInEntries = fixtureSpecs.map((spec) => {
    const match = manifestEntries.find((m) => m.cartridgeId === spec.cartridgeId);
    const manifestEnableTelemetry =
      typeof match?.enableTelemetry === "boolean"
        ? match.enableTelemetry
        : match?.quirks?.idTelemetryV1 === true
          ? true
          : typeof spec.enableTelemetry === "boolean"
            ? spec.enableTelemetry
            : undefined;
    return {
      ...spec,
      title: match?.title || spec.title,
      sha256: match?.sha256 || null,
      spdx: match?.spdx || sys.license.spdx,
      url: `/try/platforms/fixtures/${dirName}/${spec.file}`,
      ...(typeof manifestEnableTelemetry === "boolean"
        ? { enableTelemetry: manifestEnableTelemetry }
        : {}),
    };
  });

  const [publishedCarts, vendoredCarts] = await Promise.all([
    fetchPublishedCartridges(sys.systemId, requestedAppId),
    fetchVendoredCartridges(sys.systemId),
  ]);
  const cartEntries = mergeAndFilterCartridges({
    builtIn: builtInEntries,
    published: publishedCarts,
    vendored: vendoredCarts,
    query: "",
  });

  if (seq !== switchSeq) return;

  const mod = await importAdapterModule(sys);
  const coreOpts = await fetchCoreBytes(sys.systemId);
  if (seq !== switchSeq) return;

  const coreSpec = CORE_WASM_PATHS[sys.systemId];
  const coreBytes = coreOpts && coreSpec ? coreOpts[coreSpec.optionKey] : null;
  activeCoreWasmSha256 = coreBytes instanceof Uint8Array ? sha256Hex(coreBytes) : null;

  const adapter = coreOpts ? mod.createAdapter(coreOpts) : mod.createAdapter();
  rawActiveAdapter = adapter;
  activeAdapter = adapter;

  const loadCart = async (entry, expectedShaPrefix = null) => {
    stopRunLoop();
    vmAudio.reset();
    vmAudio.suspend();
    const loadId = (activeLoadSeq += 1);
    const loadStart = performance.now();
    let romBytes;
    try {
      romBytes = await fetchCartridgeBytes(entry);
    } catch (err) {
      if (seq !== switchSeq || loadId !== activeLoadSeq) return;
      supportMode = "degraded";
      degradedReason =
        err?.message || `failed to fetch fixture '${entry.cartridgeId || entry.slug || "cartridge"}'`;
      setStatus(
        err?.status
          ? `Failed to fetch fixture ${entry.title}: HTTP ${err.status}`
          : degradedReason,
        "degraded",
      );
      renderDiagnostics();
      return;
    }
    if (seq !== switchSeq || loadId !== activeLoadSeq) return;
    const val = adapter.validate(romBytes, { cartId: entry.cartridgeId, profileId: sys.profileId });
    if (val && val.ok === false) {
      supportMode = "degraded";
      degradedReason = `validate failed: ${val.code}`;
      setStatus(`Fixture validation failed: ${val.reason || val.code}`, "degraded");
      renderDiagnostics();
      return;
    }
    const rawValDigest =
      typeof val?.digest === "string" && SHA256_RE.test(val.digest.toLowerCase())
        ? val.digest.toLowerCase()
        : null;
    const bytesDigest = sha256Hex(romBytes);
    const validatedDigest = rawValDigest
      ? rawValDigest === bytesDigest
        ? rawValDigest
        : null
      : bytesDigest;
    const pinCheck = verifyPinnedEntrySha256(entry, validatedDigest, expectedShaPrefix);
    if (!pinCheck.ok) {
      supportMode = "degraded";
      degradedReason = pinCheck.reason;
      setStatus(degradedReason, "degraded");
      renderFrameToDom();
      renderDiagnostics();
      return;
    }
    const recorded = wrapAdapterForCartridge(adapter, {
      sys,
      entry,
      romSha256: validatedDigest || bytesDigest,
      coreWasmSha256: activeCoreWasmSha256,
    });
    const loadRes = await recorded.load(romBytes, {
      cartId: entry.cartridgeId,
      profileId: sys.profileId,
    });
    if (seq !== switchSeq || loadId !== activeLoadSeq) return;
    if (loadRes && loadRes.ok === false) {
      supportMode = "degraded";
      degradedReason = `load failed: ${loadRes.code}`;
      setStatus(`Fixture load failed: ${loadRes.reason || loadRes.code}`, "degraded");
      renderDiagnostics();
      return;
    }

    // Warm up cold-boot LCD-off frame on GB/GBC if Frame 0 reports completed === false.
    const tGuest0 = performance.now();
    let frameRes = recorded.runFrame();
    if (frameRes && frameRes.ok === true && frameRes.completed === false) {
      frameRes = recorded.runFrame();
    }
    lastGuestMs = performance.now() - tGuest0;
    lastColdLaunchMs = performance.now() - loadStart;
    lastFrameMs = lastGuestMs;
    activeCartEntry = entry;
    activeCartBytes = romBytes instanceof Uint8Array ? romBytes.slice() : new Uint8Array(romBytes);
    const loadedDigest =
      typeof loadRes?.digest === "string" && SHA256_RE.test(loadRes.digest.toLowerCase())
        ? loadRes.digest.toLowerCase()
        : null;
    const manifestDigest =
      typeof entry?.sha256 === "string" && SHA256_RE.test(entry.sha256.toLowerCase())
        ? entry.sha256.toLowerCase()
        : null;
    activeCartDigest = loadedDigest || validatedDigest || manifestDigest || null;
    supportMode = "supported";
    degradedReason = null;

    updateActiveAppBanner(activeCartEntry);
    renderFrameToDom();
    lastFrameMs = (lastGuestMs || 0) + (lastRenderMs || 0);
    setStatus(
      `Loaded ${entry.title} on ${sys.displayName} (${sys.limits.width}x${sys.limits.height} · ${sys.capabilities.stepMode}).`,
      "supported",
    );
    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshPersonalBestUi();
    refreshDebuggerPanel(true);
    void triggerFirstLoadNoticeForCurrentLoad();
    if (sys.capabilities?.stepMode !== "turn") {
      startRunLoop();
    }
  };

  const onLoadStandardEntry = (entry) => loadCart(entry, entry?.sha256 || null);
  activeCatalogState = {
    ...activeCatalogState,
    sys,
    builtIn: builtInEntries,
    published: publishedCarts,
    vendored: vendoredCarts,
    framingParams,
    onLoadEntry: onLoadStandardEntry,
  };
  updateCatalogScopeTabs();
  rerenderActiveCartridgeCatalog();

  const matchedByAppId = requestedAppId
    ? cartEntries.find((c) => c && c.appId === requestedAppId) || null
    : null;
  const { matched: slugCart, notFound: slugNotFound } = selectStandardCartEntry(
    cartEntries,
    matchedByAppId ? null : requestedSlug,
  );
  const initialCart = requestedAppId ? matchedByAppId : slugCart;
  const notFound = requestedAppId ? !matchedByAppId : slugNotFound;
  if (notFound) {
    activeCartEntry = null;
    activeCartDigest = null;
    supportMode = "degraded";
    degradedReason = `unknown cartridge slug '${requestedSlug}' for '${sys.systemId}'`;
    setStatus(degradedReason, "degraded");
    renderFrameToDom();
    renderDiagnostics();
    return;
  }

  if (initialCart) {
    if (requestedShaPrefix) {
      const manifestCheck = verifyShaPrefix(initialCart.sha256, requestedShaPrefix);
      if (!manifestCheck.ok) {
        supportMode = "degraded";
        degradedReason = `deep-link sha256 '${requestedShaPrefix}' does not match '${initialCart.cartridgeId}'`;
        setStatus(degradedReason, "degraded");
        renderFrameToDom();
        renderDiagnostics();
        return;
      }
    }
    await loadCart(initialCart, requestedShaPrefix);
    if (seq !== switchSeq) return;
    if (supportMode === "supported") {
      lastColdLaunchMs = performance.now() - tStart;
      renderDiagnostics();
    }
  } else {
    supportMode = "degraded";
    degradedReason = "no bundled fixture configured";
    setStatus(`${sys.displayName} ready (no default fixture configured).`, "degraded");
    renderFrameToDom();
    renderDiagnostics();
  }
}

export function formatRuntimeClassification(sys) {
  const nonEmptyStr = (v) => (typeof v === "string" && v.trim() ? v.trim() : "");
  const runtimeKind = nonEmptyStr(sys?.runtimeKind) || "cartridge-machine";
  const rocAppPlatform = sys?.rocAppPlatform === true;
  const compat = sys?.compatibility && typeof sys.compatibility === "object" ? sys.compatibility : null;
  const tier = nonEmptyStr(compat?.tier) || "cartridge-runtime";
  const badge = rocAppPlatform
    ? "ID App Platform"
    : tier === "clean-room-subset"
      ? "Cartridge Machine · Clean-Room Subset"
      : tier === "homebrew-subset"
        ? "Cartridge Machine · Homebrew Subset"
        : tier === "fixture-preview"
          ? "Fixture / Preview Subset"
          : "Cartridge Machine Runtime";
  const upstreamName =
    nonEmptyStr(compat?.upstreamName) ||
    nonEmptyStr(sys?.displayName) ||
    nonEmptyStr(sys?.systemId) ||
    "Unknown";
  const safeExts = Array.isArray(sys?.extensions)
    ? sys.extensions.filter((e) => typeof e === "string" && e.trim())
    : [];
  const guestFormat =
    nonEmptyStr(compat?.guestFormat) ||
    (safeExts.length > 0 ? safeExts.join(", ") : "cartridge");
  const meta = `Upstream: ${upstreamName} · Tier: ${tier} · Guest format: ${guestFormat}`;
  const rawScope = typeof compat?.scope === "string" ? compat.scope.trim() : "";
  const nonPlatformNotice = "Not an ID app platform (promotion requires #21467 conformance).";
  let scope;
  if (rocAppPlatform) {
    scope = rawScope || "Verified ID app execution platform (#21467).";
  } else if (rawScope) {
    const trailingNoticeSuffixRe =
      /not an ID(?:\/Roc)? app(?: execution)? platform(?:\s{0,32}\([^()]{0,256}#21467[^()]{0,256}\))?$/i;
    let end = rawScope.length;
    const trimTrailingSep = () => {
      while (
        end > 0 &&
        (rawScope[end - 1] === "." || rawScope[end - 1] === ";" || /\s/u.test(rawScope[end - 1]))
      ) {
        end -= 1;
      }
    };
    trimTrailingSep();
    while (end > 0) {
      const windowStart = Math.max(0, end - 640);
      const tail = rawScope.slice(windowStart, end);
      const match = trailingNoticeSuffixRe.exec(tail);
      if (!match) break;
      const matchStart = windowStart + match.index;
      if (matchStart > 0 && !/[\s.;]/u.test(rawScope[matchStart - 1])) break;
      end = matchStart;
      trimTrailingSep();
    }
    const cleaned = rawScope.slice(0, end);
    const baseScope = cleaned
      ? /[.!?]$/.test(cleaned)
        ? cleaned
        : `${cleaned}.`
      : "";
    scope = baseScope ? `${baseScope} ${nonPlatformNotice}` : nonPlatformNotice;
  } else {
    scope = nonPlatformNotice;
  }
  return { runtimeKind, rocAppPlatform, tier, badge, upstreamName, guestFormat, meta, scope };
}

async function activateSystem(systemId, requestedSlug, requestedShaPrefix, framingParams, requestedAppId = null) {
  stopRunLoop();
  vmAudio.reset();
  vmAudio.suspend();
  debuggerController.resetForSystem();
  const seq = (switchSeq += 1);
  const sys = defaultRegistry.get(systemId);
  if (!sys) {
    supportMode = "degraded";
    degradedReason = `unknown system '${systemId}'`;
    setStatus(
      `Unknown system console '${systemId}'. Select one of the ${defaultRegistry.list().length} registered consoles above.`,
      "degraded",
    );
    renderDiagnostics();
    refreshDebuggerPanel(true);
    return;
  }

  // Persist save (if supported) and unconditionally tear down outgoing adapter on system switch.
  activeLoadSeq += 1;
  clearConsoleKeys();
  if (activeAdapter) {
    if (activeSystem?.capabilities?.save && !activeCartEntry?.isLocal && typeof activeAdapter.snapshot === "function") {
      try {
        const snap = activeAdapter.snapshot();
        if (snap && snap.ok && snap.envelope) {
          saveStore.put(snap.envelope);
        }
      } catch {
        // Ignore snapshot errors when switching consoles.
      }
    }
    try {
      activeAdapter.pause?.();
      activeAdapter.eject?.();
      activeAdapter.dispose?.();
    } catch {
      // Ignore teardown errors when switching consoles.
    }
  }

  activeSystem = sys;
  rawActiveAdapter = null;
  activeAdapter = null;
  activeCoreWasmSha256 = null;
  activeWatchDescriptor = null;
  activeReplayBoardId = "main";
  activeCartEntry = null;
  activeCartDigest = null;
  activeCartBytes = null;
  const lbBoardSelect = $("leaderboard-board-select");
  if (lbBoardSelect) lbBoardSelect.replaceChildren();
  supportMode = "supported";
  degradedReason = null;
  lastColdLaunchMs = null;
  lastFrameMs = null;
  lastGuestMs = null;
  lastRenderMs = null;

  updateActiveAppBanner(null);

  const fileInput = $("cartridge-file-input");
  if (fileInput) {
    fileInput.accept = Array.isArray(sys.extensions) ? sys.extensions.join(",") : "";
    fileInput.value = "";
  }
  const searchInput = $("cartridge-search");
  if (searchInput) searchInput.value = "";

  document.title = `${sys.displayName} — Cartridge Machine Console`;
  const heading = $("system-heading");
  if (heading) heading.textContent = sys.displayName;
  const sub = $("system-subtitle");
  if (sub) {
    sub.textContent = `${sys.systemId} · profile ${sys.profileId} · ${sys.status} · ${sys.capabilities.display} (${sys.capabilities.stepMode}) · ${sys.license.spdx}`;
  }
  const clsInfo = formatRuntimeClassification(sys);
  const clsCard = $("runtime-classification");
  if (clsCard) {
    clsCard.dataset.runtimeKind = clsInfo.runtimeKind;
    clsCard.dataset.rocAppPlatform = String(clsInfo.rocAppPlatform);
    clsCard.dataset.compatibilityTier = clsInfo.tier;
  }
  const badgeEl = $("classification-badge");
  if (badgeEl) badgeEl.textContent = clsInfo.badge;
  const metaEl = $("compatibility-meta");
  if (metaEl) metaEl.textContent = clsInfo.meta;
  const scopeEl = $("compatibility-scope");
  if (scopeEl) scopeEl.textContent = clsInfo.scope;
  const textForm = $("text-input-form");
  if (textForm) {
    textForm.hidden = sys.capabilities.stepMode !== "turn" || sys.capabilities.display !== "text-stream";
  }

  updateSwitcherSelection(sys.systemId);
  syncVmTelemetryCheckbox(sys, null);
  catalogDisplayLimit = CATALOG_PAGE_SIZE;
  controllerPad?.setSystem(sys);
  updateStepInstrButtonState(sys);
  setStatus(`Loading ${sys.displayName}…`, "supported");
  renderDiagnostics();
  refreshReplayAndWatchUi();
  refreshPersonalBestUi();
  refreshDebuggerPanel(true);

  try {
    if (CHIP8_SYSTEMS.has(sys.systemId)) {
      await activateChip8Family(sys, requestedSlug, requestedShaPrefix, framingParams, seq, requestedAppId);
    } else {
      await activateStandardSystem(sys, requestedSlug, requestedShaPrefix, framingParams, seq, requestedAppId);
    }
  } catch (err) {
    if (seq !== switchSeq) return;
    supportMode = "degraded";
    degradedReason = err instanceof Error ? err.message : "console initialization error";
    setStatus(`${sys.displayName} degraded mode: ${degradedReason}`, "degraded");
    renderFrameToDom();
    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshDebuggerPanel(true);
  }
  if (seq === switchSeq) {
    void triggerFirstLoadNoticeForCurrentLoad();
  }
}

export function tickChip8Once(adapter, sys, running) {
  if (running || !CHIP8_SYSTEMS.has(sys?.systemId) || typeof adapter?.tickTimer !== "function") {
    return { ok: false, code: "tick_unavailable", reason: "Pause an inserted CHIP-8 cartridge to tick." };
  }
  return adapter.tickTimer(1);
}

function renderChip8State() {
  const out = $("chip8-state");
  const tick = $("btn-tick");
  if (!out || !tick) return;
  const family = CHIP8_SYSTEMS.has(activeSystem?.systemId);
  out.hidden = tick.hidden = !family;
  if (!family) {
    out.textContent = "";
    return;
  }
  const rec = activeCartBytes ? activeAdapter?.getRecords?.() : null;
  const running = runningTimer !== null;
  tick.disabled = running || !rec?.has_cart || !activeAdapter?.tickTimer;
  if (!rec?.has_cart) {
    out.textContent = "No cartridge inserted";
    return;
  }
  const state = rec.halted ? `Halted ${rec.error || ""}` : running ? "Running" : "Paused";
  out.textContent = [
    activeCartEntry?.title,
    rec.cart_profile,
    state,
    `PC 0x${rec.pc.toString(16).padStart(4, "0")}`,
    `Cycles ${rec.cycles}`,
    `Delay ${rec.dt}`,
    `Sound ${rec.st}`,
    `${rec.tickrate} instructions/frame`,
  ].join(" · ");
}

function updateStepInstrButtonState(sys) {
  const btn = $("btn-step-instr");
  if (!btn) return;
  const supported = sys?.capabilities?.stepMode === "instruction";
  btn.disabled = !supported;
  btn.title = supported
    ? "Step 1 CPU instruction (F11)"
    : "Instruction stepping is only supported on instruction-mode VMs";
}

function handleStepResult(res, bpHit) {
  renderFrameToDom();
  lastFrameMs = (lastGuestMs || 0) + (lastRenderMs || 0);
  if (CHIP8_SYSTEMS.has(activeSystem?.systemId)) {
    setStatus(res?.records?.halted ? "Execution halted." : "Paused after manual step.", supportMode);
  }
  if (res && res.ok === false) {
    setStatus(`Execution paused: ${res.reason || res.code || "halted"}`, "degraded");
    stopRunLoop();
  }
  if (bpHit?.hit) {
    stopRunLoop();
    if (typeof activeAdapter?.pause === "function") {
      activeAdapter.pause();
    }
    setStatus(
      `Breakpoint hit at ${formatHexAddress(bpHit.pc)} on ${activeSystem?.displayName || "console"}.`,
      supportMode,
    );
  }
  renderDiagnostics();
  refreshReplayAndWatchUi();
  refreshDebuggerPanel(true);
}

function stepFrameOnce() {
  if (!activeAdapter) return;
  stopRunLoop();
  if (CHIP8_SYSTEMS.has(activeSystem?.systemId)) activeAdapter.pause?.();
  debuggerController.clearHit();
  const t0 = performance.now();
  const res = stepSingleFrame(activeAdapter);
  lastGuestMs = performance.now() - t0;
  const bpHit = debuggerController.checkBreakpointHit(activeAdapter);
  handleStepResult(res, bpHit);
}

function stepInstrOnce() {
  if (!activeAdapter) return;
  stopRunLoop();
  if (CHIP8_SYSTEMS.has(activeSystem?.systemId)) activeAdapter.pause?.();
  debuggerController.clearHit();
  const t0 = performance.now();
  const res = stepSingleInstruction(activeAdapter, activeSystem);
  lastGuestMs = performance.now() - t0;
  if (res && res.code === "frame_only") {
    setStatus(res.reason, supportMode);
    refreshDebuggerPanel(true);
    return;
  }
  const bpHit = debuggerController.checkBreakpointHit(activeAdapter);
  handleStepResult(res, bpHit);
}

function pauseExecution() {
  stopRunLoop();
  vmAudio.suspend();
  if (activeAdapter && typeof activeAdapter.pause === "function") {
    activeAdapter.pause();
  }
  setStatus(`Paused ${activeSystem?.displayName || "console"}.`, supportMode);
  renderDiagnostics();
  refreshReplayAndWatchUi();
  refreshDebuggerPanel(true);
}

function startRunLoop() {
  if (!activeAdapter) return;
  stopRunLoop();
  debuggerController.clearHit();
  if (typeof activeAdapter.resume === "function") {
    const resumeRes = activeAdapter.resume();
    if (resumeRes && resumeRes.ok === false) {
      setStatus(
        `Run refused: ${resumeRes.reason || resumeRes.code || "not loaded"}`,
        "degraded",
      );
      renderDiagnostics();
      refreshDebuggerPanel(true);
      return;
    }
  }
  vmAudio.resume();
  const hz = Math.max(1, Math.min(60, activeSystem?.limits?.targetHz || 60));
  runningTimer = setInterval(() => {
    if (!activeAdapter || document.hidden) return;
    const t0 = performance.now();
    const { res, bpHit } = runFrameWithBreakpoints(
      activeAdapter,
      activeSystem,
      debuggerController,
    );
    lastGuestMs = performance.now() - t0;
    drainAdapterAudio(activeAdapter, activeSystem?.systemId);
    renderFrameToDom();
    lastFrameMs = lastGuestMs + (lastRenderMs || 0);
    if (res && res.ok === false) {
      stopRunLoop();
      vmAudio.suspend();
      setStatus(`Execution paused: ${res.reason || res.code || "halted"}`, "degraded");
      renderDiagnostics();
      refreshDebuggerPanel(true);
      return;
    } else if (res && (res.halted === true || res.records?.halted === true)) {
      stopRunLoop();
      vmAudio.suspend();
      setStatus(`Execution halted on ${activeSystem?.displayName || "console"}.`, supportMode);
      renderDiagnostics();
      refreshDebuggerPanel(true);
      const haltDiag =
        typeof activeAdapter.getDiagnostics === "function"
          ? activeAdapter.getDiagnostics() || {}
          : {};
      const haltFrames =
        Number.isInteger(haltDiag.frameCount) && haltDiag.frameCount >= 0
          ? haltDiag.frameCount
          : 0;
      if (isAutoSubmitReplayEnabled() && haltFrames >= 10) {
        void submitCurrentReplay({ trigger: "vm_halt" });
      }
      return;
    }

    if (bpHit?.hit) {
      stopRunLoop();
      vmAudio.suspend();
      if (typeof activeAdapter.pause === "function") {
        activeAdapter.pause();
      }
      setStatus(
        `Breakpoint hit at ${formatHexAddress(bpHit.pc)} on ${activeSystem?.displayName || "console"}.`,
        supportMode,
      );
      renderDiagnostics();
      refreshDebuggerPanel(true);
      return;
    }

    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshDebuggerPanel(false);
  }, Math.round(1000 / hz));
  setStatus(`Running ${activeSystem?.displayName || "console"} at ${hz} Hz.`, supportMode);
  renderChip8State();
  refreshDebuggerPanel(true);
}

function wireControls() {
  $("btn-run")?.addEventListener("click", () => {
    vmAudio.unlock();
    startRunLoop();
  });

  $("btn-tick")?.addEventListener("click", () => {
    const res = tickChip8Once(activeAdapter, activeSystem, runningTimer !== null);
    if (!res.ok) {
      setStatus(res.reason || res.code, "degraded");
      return;
    }
    setStatus("Advanced the delay and sound timers by one 60 Hz tick.", supportMode);
    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshDebuggerPanel(true);
  });

  $("btn-audio-mute")?.addEventListener("click", () => {
    vmAudio.unlock();
    vmAudio.setMuted(!vmAudio.getState().muted);
    syncAudioControlsUi();
  });

  $("audio-volume")?.addEventListener("input", (ev) => {
    vmAudio.unlock();
    const raw = Number(ev.target?.value);
    if (Number.isFinite(raw)) {
      vmAudio.setVolume(raw / 100);
      syncAudioControlsUi();
    }
  });
  syncAudioControlsUi();

  if (!audioLifecycleWired && typeof window !== "undefined") {
    audioLifecycleWired = true;
    const onUserGestureUnlock = () => {
      vmAudio.unlock();
    };
    window.addEventListener("pointerdown", onUserGestureUnlock, { passive: true });
    window.addEventListener("keydown", onUserGestureUnlock, { passive: true });
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", () => {
        if (document.hidden) {
          vmAudio.suspend();
        } else if (runningTimer !== null) {
          vmAudio.resume();
        }
      });
    }
    const onTeardown = () => {
      vmAudio.destroy();
    };
    window.addEventListener("pagehide", onTeardown);
    window.addEventListener("beforeunload", onTeardown);
  }

  $("btn-pause")?.addEventListener("click", () => {
    pauseExecution();
  });

  $("btn-step")?.addEventListener("click", () => {
    stepFrameOnce();
  });

  $("btn-step-instr")?.addEventListener("click", () => {
    stepInstrOnce();
  });

  $("btn-toggle-controller")?.addEventListener("click", () => {
    const padMount = $("vm-controller-pad");
    const btn = $("btn-toggle-controller");
    controllerVisible = !controllerVisible;
    if (padMount) padMount.hidden = !controllerVisible;
    if (btn) btn.setAttribute("aria-expanded", String(controllerVisible));
  });

  const padMount = $("vm-controller-pad");
  if (padMount && !controllerPad) {
    controllerPad = createControllerPad({
      mount: padMount,
      systemDescriptor: activeSystem,
      onKeyDown(key) {
        if (!activeAdapter || typeof activeAdapter.keyDown !== "function") return;
        activeAdapter.keyDown(key);
        pressedKeys.add(key);
      },
      onKeyUp(key) {
        if (!activeAdapter || typeof activeAdapter.keyUp !== "function") return;
        activeAdapter.keyUp(key);
        pressedKeys.delete(key);
      },
      onTextCommand(cmd) {
        if (!activeAdapter || typeof activeAdapter.sendText !== "function") return;
        const input = $("text-command");
        if (input) input.value = cmd;
        const form = $("text-input-form");
        if (form && typeof form.requestSubmit === "function") {
          form.requestSubmit();
        } else {
          activeAdapter.sendText(cmd);
          renderFrameToDom();
          refreshDebuggerPanel(true);
        }
      },
    });
    if (typeof requestAnimationFrame === "function" && gamepadRafId === null) {
      const pollLoop = () => {
        if (!document.hidden) {
          controllerPad?.pollGamepads();
        }
        gamepadRafId = requestAnimationFrame(pollLoop);
      };
      gamepadRafId = requestAnimationFrame(pollLoop);
    }
  }

  $("btn-reset")?.addEventListener("click", () => {
    stopRunLoop();
    vmAudio.reset();
    vmAudio.suspend();
    debuggerController.clearHit();
    if (!activeAdapter || typeof activeAdapter.resetSameRom !== "function") return;
    const res = activeAdapter.resetSameRom();
    if (res && res.ok === false) {
      setStatus(`Reset refused: ${res.reason || res.code}`, "degraded");
    } else {
      lastAutoSubmittedReplayKey = null;
      lastObservedWatchTerminal = false;
      lastObservedWatchLevel = null;
      if (CHIP8_SYSTEMS.has(activeSystem?.systemId)) {
        // Reset returns to the pinned image's entry point with timers stopped.
        clearConsoleKeys();
        activeAdapter.pause?.();
      } else {
        activeAdapter.runFrame();
      }
      renderFrameToDom();
      setStatus(`Reset ${activeCartEntry?.title || activeSystem?.displayName} (same ROM).`, supportMode);
    }
    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshDebuggerPanel(true);
  });

  $("btn-save")?.addEventListener("click", () => {
    if (!activeAdapter || typeof activeAdapter.snapshot !== "function") return;
    const t0 = performance.now();
    const snap = activeAdapter.snapshot();
    if (!snap || snap.ok === false || !snap.envelope) {
      setStatus(`Snapshot unavailable: ${snap?.reason || snap?.code || "not loaded"}`, "degraded");
      return;
    }
    if (
      typeof snap.envelope.sha256 === "string" &&
      SHA256_RE.test(snap.envelope.sha256.toLowerCase())
    ) {
      activeCartDigest = snap.envelope.sha256.toLowerCase();
    }
    const put = saveStore.put(snap.envelope);
    lastSaveMs = performance.now() - t0;
    if (put.ok) {
      setStatus(`Saved state (${put.key}).`, supportMode);
    } else {
      setStatus(`Save rejected: ${put.reason || put.code}`, "degraded");
    }
    renderDiagnostics();
  });

  $("btn-restore")?.addEventListener("click", () => {
    if (!activeAdapter || !activeSystem || typeof activeAdapter.restore !== "function") return;
    const { systemId, profileId, sha256 } = resolveSaveLookupIdentity({
      adapter: activeAdapter,
      activeSystem,
      activeCartDigest,
      activeCartEntry,
    });
    if (!systemId || !profileId || !sha256) {
      setStatus("No active cartridge digest to restore.", "degraded");
      renderDiagnostics();
      return;
    }
    let stored = null;
    try {
      stored = saveStore.get(systemId, profileId, sha256);
    } catch {
      setStatus("Invalid save key for active cartridge.", "degraded");
      renderDiagnostics();
      return;
    }
    if (!stored) {
      setStatus("No saved state stored for this cartridge yet.", supportMode);
      return;
    }
    const res = activeAdapter.restore(stored);
    if (res && res.ok === false) {
      setStatus(`Restore failed: ${res.reason || res.code}`, "degraded");
    } else {
      renderFrameToDom();
      setStatus("Restored saved state.", supportMode);
    }
    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshDebuggerPanel(true);
  });

  $("btn-eject")?.addEventListener("click", () => {
    activeLoadSeq += 1;
    stopRunLoop();
    vmAudio.reset();
    vmAudio.suspend();
    clearConsoleKeys();
    debuggerController.clearHit();
    if (activeAdapter && typeof activeAdapter.eject === "function") {
      activeAdapter.eject();
    }
    activeCartEntry = null;
    activeCartDigest = null;
    activeCartBytes = null;
    activeWatchDescriptor = null;
    updateActiveAppBanner(null);
    renderFrameToDom();
    setStatus(`Ejected cartridge from ${activeSystem?.displayName || "console"}.`, supportMode);
    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshPersonalBestUi();
    refreshDebuggerPanel(true);
  });

  $("btn-toggle-debugger")?.addEventListener("click", () => {
    debuggerController.toggleOpen();
    refreshDebuggerPanel(true);
  });

  // Gap 2: Global interactive keyboard + canvas pointer input binding routed through activeAdapter.
  if (!keyboardWired && typeof window !== "undefined") {
    keyboardWired = true;
    window.addEventListener("keydown", (ev) => {
      if (!activeAdapter || !activeSystem) return;
      if (ev.repeat) return;
      if (ev.ctrlKey || ev.metaKey || ev.altKey) return;
      if (isEditableTarget(ev.target)) return;
      if (
        handleDebuggerShortcut(ev, {
          onTogglePause: () => (runningTimer !== null ? pauseExecution() : startRunLoop()),
          onStepFrame: () => stepFrameOnce(),
          onStepInstr: () => stepInstrOnce(),
        })
      ) {
        return;
      }
      if (activeSystem.capabilities?.display === "text-stream" && activeSystem.systemId !== "roc") return;
      const mapped = mapKeyboardEventToAdapterKey(ev, activeSystem.systemId);
      if (!mapped) return;
      let handled = false;
      if (typeof activeAdapter.keyDown === "function") {
        const res = activeAdapter.keyDown(mapped);
        handled = res !== false && res?.ok !== false;
        if (!handled && typeof ev.code === "string" && ev.code && ev.code !== mapped) {
          const fallbackRes = activeAdapter.keyDown(ev.code);
          handled = fallbackRes !== false && fallbackRes?.ok !== false;
          if (handled) {
            pressedKeys.add(ev.code);
            keyboardPressedKeys.add(ev.code);
          }
        } else if (handled) {
          pressedKeys.add(mapped);
          keyboardPressedKeys.add(mapped);
        }
      }
      controllerPad?.setPressedKeys(keyboardPressedKeys);
      if (handled && (ev.key === " " || String(ev.key || "").startsWith("Arrow"))) {
        ev.preventDefault?.();
      }
    });

    window.addEventListener("keyup", (ev) => {
      if (!activeAdapter || !activeSystem) return;
      if (isEditableTarget(ev.target)) return;
      const mapped = mapKeyboardEventToAdapterKey(ev, activeSystem.systemId);
      if (typeof activeAdapter.keyUp === "function") {
        if (mapped) {
          keyboardPressedKeys.delete(mapped);
          activeAdapter.keyUp(mapped);
          pressedKeys.delete(mapped);
        }
        if (typeof ev.code === "string" && ev.code && ev.code !== mapped) {
          keyboardPressedKeys.delete(ev.code);
          activeAdapter.keyUp(ev.code);
          pressedKeys.delete(ev.code);
        }
      }
      controllerPad?.setPressedKeys(keyboardPressedKeys);
    });

    window.addEventListener("blur", () => {
      if (!activeAdapter || typeof activeAdapter.keyUp !== "function") {
        pressedKeys.clear();
        keyboardPressedKeys.clear();
        controllerPad?.releaseAll?.();
        controllerPad?.setPressedKeys(keyboardPressedKeys);
        return;
      }
      for (const k of pressedKeys) {
        try {
          activeAdapter.keyUp(k);
        } catch {
          // ignore blur key release errors
        }
      }
      pressedKeys.clear();
      keyboardPressedKeys.clear();
      controllerPad?.releaseAll?.();
      controllerPad?.setPressedKeys(keyboardPressedKeys);
    });

    const screenCanvas = $("vm-screen");
    if (screenCanvas) {
      const forwardPointer = (ev) => {
        if (!activeAdapter || !activeSystem) return;
        const inputs = activeSystem.capabilities?.input;
        if (!Array.isArray(inputs) || (!inputs.includes("mouse") && !inputs.includes("pointer"))) {
          return;
        }
        if (typeof activeAdapter.setInput !== "function") return;
        const rect =
          typeof screenCanvas.getBoundingClientRect === "function"
            ? screenCanvas.getBoundingClientRect()
            : { left: 0, top: 0, width: screenCanvas.width || 160, height: screenCanvas.height || 160 };
        const scaleX = rect.width > 0 ? (screenCanvas.width || 160) / rect.width : 1;
        const scaleY = rect.height > 0 ? (screenCanvas.height || 160) / rect.height : 1;
        const mouseX = Math.max(0, Math.round(((ev.clientX ?? 0) - rect.left) * scaleX));
        const mouseY = Math.max(0, Math.round(((ev.clientY ?? 0) - rect.top) * scaleY));
        const mouseButtons = typeof ev.buttons === "number" ? ev.buttons & 0x7 : 0;
        activeAdapter.setInput({ mouseX, mouseY, mouseButtons });
      };
      screenCanvas.addEventListener("pointermove", forwardPointer);
      screenCanvas.addEventListener("pointerdown", forwardPointer);
      screenCanvas.addEventListener("pointerup", forwardPointer);
    }
  }

  // Option 2: Replay timeline scrubber, export JSON, and Save & Verify Replay upload.
  const scrubber = $("replay-scrubber");
  if (scrubber) {
    const onScrub = async () => {
      scrubberDragging = true;
      stopRunLoop();
      const target = Number(scrubber.value);
      if (Number.isInteger(target) && typeof activeAdapter?.seekToFrame === "function") {
        const res = await activeAdapter.seekToFrame(target);
        renderFrameToDom();
        if (res && res.ok === false) {
          setStatus(`Scrub failed: ${res.reason || res.code}`, "degraded");
        }
      }
      scrubberDragging = false;
      refreshReplayAndWatchUi();
      refreshDebuggerPanel(true);
    };
    scrubber.addEventListener("input", () => {
      void onScrub();
    });
    scrubber.addEventListener("change", () => {
      void onScrub();
    });
  }

  $("btn-export-replay")?.addEventListener("click", () => {
    if (!activeAdapter || typeof activeAdapter.exportReplayJson !== "function") {
      setStatus("No active recorded replay to export.", "degraded");
      return;
    }
    const json = activeAdapter.exportReplayJson();
    if (typeof Blob === "function" && typeof URL?.createObjectURL === "function") {
      const blob = new Blob([json], { type: "application/json" });
      const href = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.setAttribute("href", href);
      a.setAttribute("download", `${activeCartEntry?.slug || activeSystem?.systemId || "vm"}-replay.json`);
      a.click?.();
      setTimeout(() => URL.revokeObjectURL?.(href), 1000);
    }
    setStatus(`Exported replay JSON (${json.length} bytes).`, supportMode);
  });

  $("toggle-vm-telemetry")?.addEventListener("change", (ev) => {
    const el = ev.target || $("toggle-vm-telemetry");
    const sysKey =
      normalizeTelemetrySystemKey(activeSystem) ||
      normalizeTelemetrySystemKey($("system-select")?.value);
    if (sysKey) {
      vmTelemetryUserOverrides.set(sysKey, Boolean(el?.checked));
    }
    if (el?.dataset) {
      el.dataset.userModified = "1";
      delete el.dataset.autoSynced;
    }
  });

  $("btn-submit-replay")?.addEventListener("click", () => {
    void submitCurrentReplay({ trigger: "manual" });
  });

  // Leaderboard drawer controls (verified_tier default; opt-in self-reported toggle).
  $("leaderboard-panel")?.addEventListener("toggle", () => {
    if ($("leaderboard-panel")?.open) {
      void refreshLeaderboardDrawer();
    }
  });
  $("leaderboard-board-select")?.addEventListener("change", () => {
    void refreshLeaderboardDrawer();
  });
  $("leaderboard-show-self-reported")?.addEventListener("change", () => {
    userToggledSelfReportedForScope = resolveSystemLeaderboardScope();
    void refreshLeaderboardDrawer();
  });
  $("btn-refresh-leaderboard")?.addEventListener("click", () => {
    void refreshLeaderboardDrawer();
  });

  // Option 4: Local personal bests (isolated id.vm-pb/v1) + optional unverified board submit / record_match.
  const readPbFormRecord = () => {
    const boardId = $("pb-board-id")?.value || "main";
    const metric = $("pb-metric")?.value || "points";
    const sort = metric === "timeMs" || metric === "bestLapMs" ? "asc" : "desc";
    const rawValue = $("pb-value")?.value?.trim();
    const value = rawValue !== undefined && rawValue !== "" ? Number(rawValue) : NaN;
    const rawOutcome = $("pb-outcome")?.value?.trim()?.toLowerCase() || "";
    const outcome =
      rawOutcome === "win" || rawOutcome === "loss" || rawOutcome === "draw"
        ? rawOutcome
        : undefined;
    if (!Number.isFinite(value) && !outcome) return null;
    const levelId = $("pb-level")?.value?.trim() || undefined;
    const parseOptInt = (id, minVal = 0, maxVal = 1e8) => {
      const raw = $(id)?.value?.trim();
      if (!raw) return undefined;
      const n = Number(raw);
      return Number.isSafeInteger(n) && n >= minVal && n <= maxVal ? n : undefined;
    };
    const parseOptPosNum = (id, maxVal = MAX_SPLIT_MS) => {
      const raw = $(id)?.value?.trim();
      if (!raw) return undefined;
      const n = Number(raw);
      return Number.isFinite(n) && n > 0 && n <= maxVal ? n : undefined;
    };
    const wins = parseOptInt("pb-wins", 0, 1e7);
    const losses = parseOptInt("pb-losses", 0, 1e7);
    const draws = parseOptInt("pb-draws", 0, 1e7);
    const kills = parseOptInt("pb-kills", 0, 1e8);
    const deaths = parseOptInt("pb-deaths", 0, 1e8);
    const assists = parseOptInt("pb-assists", 0, 1e8);
    const rawOppElo = $("pb-opponent-elo")?.value?.trim();
    const parsedOppElo = rawOppElo ? Number(rawOppElo) : NaN;
    const opponentElo =
      Number.isFinite(parsedOppElo) && parsedOppElo >= 100 && parsedOppElo <= 4000
        ? parsedOppElo
        : undefined;
    const opponentId = $("pb-opponent-id")?.value?.trim() || undefined;
    const laps = parseOptInt("pb-laps", 1, 1000);
    const bestLapMs = parseOptPosNum("pb-best-lap-ms", MAX_SPLIT_MS);
    const splitsMs = parseSplitsMsInput($("pb-splits-ms")?.value);
    const hasCombat =
      wins !== undefined ||
      losses !== undefined ||
      draws !== undefined ||
      kills !== undefined ||
      deaths !== undefined ||
      assists !== undefined;
    const combat = hasCombat
      ? {
          ...(wins !== undefined ? { wins } : {}),
          ...(losses !== undefined ? { losses } : {}),
          ...(draws !== undefined ? { draws } : {}),
          ...(kills !== undefined ? { kills } : {}),
          ...(deaths !== undefined ? { deaths } : {}),
          ...(assists !== undefined ? { assists } : {}),
          ...(kills !== undefined && deaths !== undefined
            ? { kda: Number(computeKda(kills, deaths, assists ?? 0).toFixed(2)) }
            : {}),
        }
      : undefined;
    return {
      boardId,
      metric,
      sort,
      value,
      ...(outcome ? { outcome } : {}),
      ...(opponentElo !== undefined ? { opponentElo } : {}),
      ...(opponentId ? { opponentId } : {}),
      ...(laps !== undefined ? { laps } : {}),
      ...(bestLapMs !== undefined ? { bestLapMs } : {}),
      ...(splitsMs ? { splitsMs } : {}),
      ...(levelId ? { levelId } : {}),
      ...(combat ? { combat } : {}),
    };
  };

  $("pb-form")?.addEventListener("submit", (ev) => {
    ev.preventDefault();
    const pbStatus = $("pb-status");
    const rec = readPbFormRecord();
    if (!rec || !Number.isFinite(rec.value)) {
      if (pbStatus) pbStatus.textContent = "Enter a valid numeric value.";
      return;
    }
    const res = saveLocalPersonalBestRecord(activeSystem, activeCartEntry, activeCartDigest, rec);
    if (!res.ok) {
      if (pbStatus) pbStatus.textContent = `Could not save local PB: ${res.reason || res.code}`;
      return;
    }
    if (pbStatus) {
      pbStatus.textContent = res.improved
        ? `Saved new local PB for ${rec.boardId} (isolated from save states).`
        : `Recorded local entry for ${rec.boardId} (existing PB remains higher).`;
    }
    refreshPersonalBestUi();
  });

  $("btn-submit-self-reported")?.addEventListener("click", async () => {
    const pbStatus = $("pb-status");
    const scope = resolveSystemLeaderboardScope();
    if (!scope || isSystemPoolExcluded(scope)) {
      if (pbStatus) pbStatus.textContent = "Pool cannot submit leaderboard scores.";
      return;
    }
    const rec = readPbFormRecord();
    if (!rec) {
      if (pbStatus) pbStatus.textContent = "Enter a valid numeric value or match outcome first.";
      return;
    }
    const registeredBoard = getBoardSpec(scope, rec.boardId, { systemId: activeSystem?.systemId });
    const isCompetitiveMatch =
      registeredBoard?.category === "match_competitive" &&
      (rec.outcome === "win" || rec.outcome === "loss" || rec.outcome === "draw");

    if (isCompetitiveMatch) {
      try {
        const resp = await fetch(`/try/league/api?scope=${encodeURIComponent(scope)}`, {
          method: "POST",
          credentials: "same-origin",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            op: "record_match",
            boardId: rec.boardId,
            outcome: rec.outcome,
            ...(rec.combat?.kills !== undefined ? { kills: rec.combat.kills } : {}),
            ...(rec.combat?.deaths !== undefined ? { deaths: rec.combat.deaths } : {}),
            ...(rec.combat?.assists !== undefined ? { assists: rec.combat.assists } : {}),
            ...(rec.opponentElo !== undefined ? { opponentElo: rec.opponentElo } : {}),
            ...(rec.opponentId ? { opponentId: rec.opponentId } : {}),
          }),
        });
        const data = await resp.json().catch(() => ({}));
        if (!resp.ok || data.ok === false) {
          if (pbStatus) {
            pbStatus.textContent = `Match submit failed: ${data.error || `HTTP ${resp.status}`}`;
          }
          return;
        }
        const newElo = data?.matchStats?.elo;
        if (pbStatus) {
          pbStatus.textContent = `Recorded ${rec.outcome} on ${rec.boardId}${Number.isFinite(newElo) ? ` (Elo ${Math.round(newElo)})` : ""}.`;
        }
        if ($("leaderboard-panel")?.open) void refreshLeaderboardDrawer();
      } catch (err) {
        if (pbStatus) {
          pbStatus.textContent = `Submit error: ${err instanceof Error ? err.message : "network error"}`;
        }
      }
      return;
    }

    if (!Number.isFinite(rec.value)) {
      if (pbStatus) pbStatus.textContent = "Enter a valid numeric value first.";
      return;
    }
    const normalizedMetric = !rec.metric || rec.metric === "score" ? "points" : rec.metric;
    const levelMetrics = {};
    if (rec.levelId) {
      if (/^\d+$/.test(rec.levelId) && Number(rec.levelId) <= 10000) {
        levelMetrics.level = Number(rec.levelId);
      } else {
        levelMetrics.levelName = rec.levelId;
      }
    }
    try {
      const resp = await fetch(`/try/league/api?scope=${encodeURIComponent(scope)}`, {
        method: "POST",
        credentials: "same-origin",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          op: "submit_self_reported",
          boardId: rec.boardId,
          score: rec.value,
          metric: normalizedMetric,
          ...(registeredBoard ? {} : { sortDirection: rec.sort }),
          metrics: {
            ...levelMetrics,
            ...(rec.laps !== undefined ? { laps: rec.laps } : {}),
            ...(rec.bestLapMs !== undefined ? { bestLapMs: rec.bestLapMs } : {}),
            ...(Array.isArray(rec.splitsMs) && rec.splitsMs.length > 0 ? { splitsMs: rec.splitsMs } : {}),
            ...(rec.combat || {}),
          },
        }),
      });
      const data = await resp.json().catch(() => ({}));
      if (!resp.ok || data.ok === false) {
        if (pbStatus) {
          pbStatus.textContent = `Submit failed: ${data.error || `HTTP ${resp.status}`}`;
        }
        return;
      }
      if (pbStatus) pbStatus.textContent = `Submitted unverified score to ${rec.boardId}.`;
      if ($("leaderboard-panel")?.open) void refreshLeaderboardDrawer();
    } catch (err) {
      if (pbStatus) {
        pbStatus.textContent = `Submit error: ${err instanceof Error ? err.message : "network error"}`;
      }
    }
  });

  $("cartridge-search")?.addEventListener("input", () => {
    catalogDisplayLimit = CATALOG_PAGE_SIZE;
    rerenderActiveCartridgeCatalog();
  });

  $("catalog-scope-bar")?.addEventListener("click", (ev) => {
    const btn = ev.target?.closest?.("[data-catalog-scope]");
    if (!btn) return;
    const nextScope = btn.getAttribute("data-catalog-scope");
    if (!nextScope || nextScope === catalogScope) return;
    catalogScope = nextScope;
    catalogDisplayLimit = CATALOG_PAGE_SIZE;
    updateCatalogScopeTabs();
    rerenderActiveCartridgeCatalog();
  });

  $("btn-load-more-catalog")?.addEventListener("click", () => {
    catalogDisplayLimit += CATALOG_PAGE_SIZE;
    rerenderActiveCartridgeCatalog();
  });

  const handleUploadedFile = async (file) => {
    if (!file) return;
    const maxBytes = activeSystem?.limits?.maxRomBytes ?? activeSystem?.limits?.maxCartridgeBytes;
    if (
      Number.isInteger(maxBytes) &&
      maxBytes > 0 &&
      typeof file.size === "number" &&
      file.size > maxBytes
    ) {
      setStatus(
        `Uploaded file (${file.size} B) exceeds ${activeSystem.displayName || activeSystem.systemId} limit (${maxBytes} B).`,
        "degraded",
      );
      return;
    }
    try {
      const pending = ++activeLoadSeq;
      const buf = await file.arrayBuffer();
      if (pending !== activeLoadSeq) return;
      await loadLocalFile(new Uint8Array(buf), file.name || "local-cartridge");
    } catch (err) {
      setStatus(
        `Failed to read local file: ${err instanceof Error ? err.message : "read error"}`,
        "degraded",
      );
    }
  };

  $("cartridge-file-input")?.addEventListener("change", (ev) => {
    const file = ev.target?.files?.[0];
    if (file) void handleUploadedFile(file);
  });

  const wireDropTarget = (el) => {
    if (!el) return;
    el.addEventListener("dragover", (ev) => {
      ev.preventDefault();
      el.setAttribute("data-drag-active", "true");
    });
    el.addEventListener("dragleave", () => {
      el.removeAttribute("data-drag-active");
    });
    el.addEventListener("drop", (ev) => {
      ev.preventDefault();
      el.removeAttribute("data-drag-active");
      const file = ev.dataTransfer?.files?.[0];
      if (file) void handleUploadedFile(file);
    });
  };
  wireDropTarget($("cartridge-dropzone"));
  wireDropTarget(document.querySelector(".viewport-wrap"));

  $("text-input-form")?.addEventListener("submit", (ev) => {
    ev.preventDefault();
    const input = $("text-command");
    const cmd = input ? input.value.trim() : "";
    if (!cmd || !activeAdapter || typeof activeAdapter.sendText !== "function") return;
    const t0 = performance.now();
    const res = activeAdapter.sendText(cmd);
    lastGuestMs = performance.now() - t0;
    if (input) input.value = "";
    renderFrameToDom();
    lastFrameMs = lastGuestMs + (lastRenderMs || 0);
    if (res && res.ok === false) {
      setStatus(`Command failed: ${res.reason || res.code}`, "degraded");
    }
    renderDiagnostics();
    refreshReplayAndWatchUi();
    refreshDebuggerPanel(true);
  });
}

async function boot() {
  const parsed = resolveRouteFromLocation();
  mountSwitcher(parsed.framingParams);
  wireControls();
  void syncFirstLoadNoticePreference({ checkbox: $("toggle-first-load-notice") });

  // Render immediate privacy-safe diagnostics & fallback notices synchronously
  // before async network fetches resolve.
  renderDiagnostics();
  refreshDebuggerPanel(true);
  const noticesMount = $("notices-mount");
  if (noticesMount) {
    noticesMount.replaceChildren(renderNoticesDom(buildRegistryFallbackNotices(), document));
  }

  const noticesPromise = loadNotices("/try/platforms/notices/").then((entries) => {
    if (noticesMount) {
      noticesMount.replaceChildren(renderNoticesDom(entries, document));
    }
  });

  const globalCatalogPromise = ensureGlobalCatalogLoaded();

  if (!parsed.ok) {
    supportMode = "degraded";
    degradedReason = parsed.reason;
    setStatus(`Invalid console route: ${parsed.reason}`, "degraded");
    renderDiagnostics();
  } else if (parsed.value.rocAppId) {
    await globalCatalogPromise;
    const matchedRoc =
      activeCatalogState.rocApps.find((a) => a.appId === parsed.value.rocAppId) ||
      normalizeRocAppEntry({ id: parsed.value.rocAppId });
    if (matchedRoc) {
      catalogScope = "roc";
      updateCatalogScopeTabs();
      rerenderActiveCartridgeCatalog();
      await loadRocApp(matchedRoc, parsed.framingParams);
    } else {
      supportMode = "degraded";
      degradedReason = `unknown Roc app '${parsed.value.rocAppId}'`;
      setStatus(degradedReason, "degraded");
      renderDiagnostics();
    }
  } else {
    await activateSystem(
      parsed.value.systemId,
      parsed.value.slug,
      parsed.value.sha256Prefix,
      parsed.framingParams,
      parsed.value.appId,
    );
  }

  await noticesPromise;
  void triggerFirstLoadNoticeForCurrentLoad();
  document.body.dataset.state = "ready";

  window.addEventListener("popstate", () => {
    const next = resolveRouteFromLocation();
    if (next.ok && next.value.rocAppId) {
      const matchedRoc =
        activeCatalogState.rocApps.find((a) => a.appId === next.value.rocAppId) ||
        normalizeRocAppEntry({ id: next.value.rocAppId });
      if (matchedRoc) {
        void loadRocApp(matchedRoc, next.framingParams).then(() =>
          triggerFirstLoadNoticeForCurrentLoad(),
        );
      }
    } else if (next.ok) {
      void activateSystem(
        next.value.systemId,
        next.value.slug,
        next.value.sha256Prefix,
        next.framingParams,
        next.value.appId,
      ).then(() => triggerFirstLoadNoticeForCurrentLoad());
    }
  });
}

if (typeof document !== "undefined" && typeof window !== "undefined") {
  const sidebar = document.getElementById("system-inspector-sidebar");
  if (sidebar) {
    bindSidebarToggle({
      sidebar,
      closeButton: document.getElementById("system-sidebar-close"),
      reopenButton: document.getElementById("system-sidebar-reopen"),
      key: "system",
    });
  }
  const initialRoute = resolveRouteFromLocation();
  const presenceAppId =
    initialRoute.ok && initialRoute.value?.rocAppId
      ? initialRoute.value.rocAppId
      : initialRoute.ok && initialRoute.value?.systemId
        ? initialRoute.value.systemId
        : "system";
  startPlayerPresence({ appId: presenceAppId });
  void boot();
}
