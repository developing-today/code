// Shared System Console Shell SPA (/try/system/<systemId>/[cart/<slug>/]).
//
// Integrates all 20 registered systems from system-registry.mjs, real positive
// fixtures & Zig WASM cores under /try/platforms/fixtures/, console-switcher.mjs
// routing & save isolation, chip8-console.mjs catalog/profiles, live privacy-safe
// diagnostics-panel.mjs, and structured commercial-safe notices-panel.mjs.

import { defaultRegistry } from "../platforms/system-registry.mjs";
import {
  buildCartRoute,
  buildSystemRoute,
  parseConsoleRoute,
} from "../platforms/console-switcher.mjs";
import { createMemorySaveStore } from "../platforms/save-envelope.mjs";
import {
  CHIP8_PROFILES,
  extractCartridgeSlug,
} from "../platforms/chip8-console.mjs";
import {
  buildDiagnosticSnapshot,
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
  formatHexAddress,
  renderDebuggerDom,
} from "./debugger-panel.mjs";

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
const debuggerController = createDebuggerController({ open: false, pageSize: 256, throttleMs: 100 });

export const FIRST_LOAD_NOTICE_STORAGE_KEY = "id.hideFirstLoadNotice";
const CART_SLUG_QUERY_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const APP_ID_QUERY_RE = /^[a-zA-Z0-9._:/-]{1,128}$/;

let activeSystem = null;
let activeAdapter = null;
let activeCartEntry = null;
let activeCartDigest = null;
let activeCatalogState = {
  sys: null,
  builtIn: [],
  published: [],
  framingParams: null,
  onLoadEntry: null,
};
let runningTimer = null;
let supportMode = "supported";
let degradedReason = null;
let lastColdLaunchMs = null;
let lastFrameMs = null;
let lastGuestMs = null;
let lastRenderMs = null;
let lastSaveMs = null;
let switchSeq = 0;
let activeLoadSeq = 0;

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
    return { cleanSearch: "", framingParams, cartSlug: null, appId: null };
  }
  const raw = afterFraming.startsWith("?") ? afterFraming.slice(1) : afterFraming;
  const params = new URLSearchParams(raw);
  let cartSlug = null;
  let appId = null;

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

  const rest = params.toString();
  return {
    cleanSearch: rest ? `?${rest}` : "",
    framingParams,
    cartSlug,
    appId,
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
    let safeRomUrl = null;
    if (typeof rawRomUrl === "string") {
      const trimmedUrl = rawRomUrl.trim();
      if (trimmedUrl && !/[\u0000-\u001f\u007f]/.test(trimmedUrl)) {
        if (trimmedUrl.startsWith("/") && !trimmedUrl.startsWith("//")) {
          safeRomUrl = trimmedUrl;
        } else {
          try {
            const parsedRom = new URL(trimmedUrl);
            if (parsedRom.protocol === "https:" && !parsedRom.username && !parsedRom.password) {
              safeRomUrl = parsedRom.href;
            }
          } catch {
            safeRomUrl = null;
          }
        }
      }
    }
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
      upstreamUrl: item.upstreamUrl || item.upstreamSourceUrl || null,
      vendorUrl: item.vendorUrl || null,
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
  const url = typeof entry.url === "string" && entry.url.trim() ? entry.url.trim() : null;
  const isPublishedDownload =
    (entry.source === "published" || entry.isPublished === true) &&
    !url &&
    typeof entry.appId === "string" &&
    entry.appId.trim().length > 0;

  let res;
  let sourceLabel;
  if (isPublishedDownload) {
    sourceLabel = `/try/store/api (download ${entry.appId.trim()})`;
    res = await fetchImpl("/try/store/api", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ op: "download", id: entry.appId.trim() }),
    });
  } else if (url) {
    sourceLabel = url;
    res = await fetchImpl(url);
  } else {
    throw new Error(`no ROM path configured for '${entry.cartridgeId || entry.slug || "cartridge"}'`);
  }

  if (!res || !res.ok) {
    const status = res?.status ?? 0;
    const err = new Error(`fixture ${sourceLabel} returned HTTP ${status}`);
    err.status = status;
    err.sourceLabel = sourceLabel;
    throw err;
  }
  return new Uint8Array(await res.arrayBuffer());
}

/**
 * Merge built-in/vendored cartridges and Launchpad-published cartridges,
 * deduplicating by `cartridgeId` and filtering by live search query.
 */
export function mergeAndFilterCartridges({ builtIn = [], published = [], query = "" } = {}) {
  const byId = new Map();
  const order = [];

  for (const entry of Array.isArray(builtIn) ? builtIn : []) {
    if (!entry || typeof entry !== "object") continue;
    const key = entry.cartridgeId || entry.slug;
    if (!key) continue;
    const normalized = { ...entry, isPublished: Boolean(entry.isPublished) };
    if (!byId.has(key)) {
      byId.set(key, normalized);
      order.push(key);
    }
  }

  for (const entry of Array.isArray(published) ? published : []) {
    if (!entry || typeof entry !== "object") continue;
    const key = entry.cartridgeId || entry.slug;
    if (!key) continue;
    if (byId.has(key)) {
      const prev = byId.get(key);
      byId.set(key, {
        ...prev,
        ...entry,
        url: entry.url || prev.url || null,
        sha256: entry.sha256 || prev.sha256 || null,
        isPublished: true,
        appId: entry.appId || prev.appId || null,
        appUrl: entry.appUrl || prev.appUrl || null,
      });
    } else {
      byId.set(key, { ...entry, isPublished: true });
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
export async function maybeShowFirstLoadNotice({
  container,
  sys,
  cartEntry,
  onOpenNotices,
  loadNoticeModule = () => import("../platforms/first-load-notice.mjs"),
  storage,
} = {}) {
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
      return { shown: false, reason: "hidden_by_user" };
    }
    mod.showWebNoticeToast({
      container,
      title: cartEntry?.title || sys?.displayName || "Cartridge Machine Console",
      license: cartEntry?.spdx || sys?.license?.spdx || "MIT OR Apache-2.0",
      author: cartEntry?.author || "developing.today LLC & contributors",
      copyright: "Copyright developing.today LLC & contributors to the project.",
      sourceUrl: cartEntry?.upstreamUrl || sys?.license?.upstreamUrl || null,
      vendorUrl: cartEntry?.vendorUrl || null,
      autoDismissMs: 3500,
      onOpenNotices,
      storage,
    });
    return { shown: true, reason: null };
  } catch {
    return { shown: false, reason: "toast_error" };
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
  const { cleanSearch, framingParams, cartSlug, appId } = extractLaunchQueryParams(location.search);
  if (location.pathname === "/try/system/" || location.pathname === "/try/system/index.html") {
    return {
      ok: true,
      value: { kind: "system", systemId: "wasm4", slug: cartSlug, sha256Prefix: null, appId },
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

function renderDiagnostics() {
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
    audioUnderruns: Number.isInteger(diag.audioUnderruns) ? diag.audioUnderruns : 0,
    coldLaunchMs: lastColdLaunchMs,
    saveMs: lastSaveMs,
    supportMode,
    degradedReason,
    remotePhases: { state: "unknown" },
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
  if (entry && entry.isPublished && entry.appId) {
    label.textContent = `Published Launchpad cartridge: ${entry.title || entry.appId}`;
    link.setAttribute("href", entry.appUrl || `/try/store/?id=${encodeURIComponent(entry.appId)}`);
    banner.hidden = false;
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
  if (!force && typeof document !== "undefined") {
    const activeEl = document.activeElement;
    if (
      activeEl &&
      typeof mount.contains === "function" &&
      mount.contains(activeEl) &&
      (activeEl.tagName === "INPUT" || activeEl.tagName === "TEXTAREA" || activeEl.tagName === "SELECT")
    ) {
      return;
    }
  }
  const now = typeof performance !== "undefined" ? performance.now() : Date.now();
  if (!debuggerController.shouldRefreshNow(now, force)) return;

  const vm = debuggerController.getViewModel(activeAdapter, {
    running: runningTimer !== null,
    systemName: activeSystem?.displayName || "",
  });
  const dom = renderDebuggerDom(vm, document, {
    onToggleOpen(isOpen) {
      debuggerController.setOpen(isOpen);
      if (toggleBtn) toggleBtn.setAttribute("aria-expanded", String(isOpen));
      if (isOpen) refreshDebuggerPanel(true);
    },
    onRun() {
      $("btn-run")?.click();
    },
    onPause() {
      $("btn-pause")?.click();
    },
    onStep() {
      $("btn-step")?.click();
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
  });
  mount.replaceChildren(dom);
}

function renderCartridgeList(sys, entries, framingParams, onLoadEntry, totalCount = null) {
  const listEl = $("cartridge-list");
  const countEl = $("cartridge-count");
  if (!listEl) return;
  listEl.replaceChildren();

  const shown = Array.isArray(entries) ? entries.length : 0;
  if (countEl) {
    const total = Number.isInteger(totalCount) ? totalCount : shown;
    countEl.textContent = shown === total ? `${shown} cartridges` : `${shown} of ${total} cartridges`;
  }

  if (!entries || entries.length === 0) {
    const li = document.createElement("li");
    li.className = "cart-item";
    li.textContent = "No matching cartridges found for this console.";
    listEl.appendChild(li);
    return;
  }

  for (const entry of entries) {
    const li = document.createElement("li");
    li.className = "cart-item";

    const meta = document.createElement("div");
    meta.className = "cart-meta";

    const label = document.createElement("span");
    label.textContent = `${entry.title} (${entry.cartridgeId})`;
    meta.appendChild(label);

    const kindBadge = document.createElement("span");
    kindBadge.className = "cart-badge";
    kindBadge.setAttribute("data-kind", entry.isPublished ? "published" : "builtin");
    kindBadge.textContent = entry.isPublished ? "Published" : "Built-in";
    meta.appendChild(kindBadge);

    if (entry.spdx) {
      const spdxBadge = document.createElement("span");
      spdxBadge.className = "cart-badge";
      spdxBadge.textContent = entry.spdx;
      meta.appendChild(spdxBadge);
    }

    li.appendChild(meta);

    const actions = document.createElement("div");
    actions.className = "cart-actions";

    const slug = entry.slug || extractCartridgeSlug(entry.cartridgeId);
    const shaPrefix = typeof entry.sha256 === "string" && entry.sha256.length >= 8
      ? entry.sha256.slice(0, 12)
      : null;
    const deepLink = appendFraming(buildCartRoute(sys.systemId, slug, shaPrefix), framingParams);

    if (entry.isPublished && entry.appId) {
      const appLink = document.createElement("a");
      appLink.className = "cart-app-link";
      appLink.setAttribute("href", entry.appUrl || `/try/store/?id=${encodeURIComponent(entry.appId)}`);
      appLink.textContent = "Go to App →";
      actions.appendChild(appLink);
    }

    const a = document.createElement("a");
    a.className = "cart-link";
    a.setAttribute("href", deepLink);
    a.textContent = "Deep Link";
    a.addEventListener("click", (ev) => {
      if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey || ev.button !== 0) return;
      ev.preventDefault();
      history.pushState(null, "", deepLink);
      if (onLoadEntry) void onLoadEntry(entry);
    });
    actions.appendChild(a);

    if (onLoadEntry) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = "Load";
      btn.addEventListener("click", () => {
        history.pushState(null, "", deepLink);
        void onLoadEntry(entry);
      });
      actions.appendChild(btn);
    }

    li.appendChild(actions);
    listEl.appendChild(li);
  }
}

function rerenderActiveCartridgeCatalog() {
  if (!activeCatalogState.sys) return;
  const searchInput = $("cartridge-search");
  const query = searchInput ? searchInput.value : "";
  const allMerged = mergeAndFilterCartridges({
    builtIn: activeCatalogState.builtIn,
    published: activeCatalogState.published,
    query: "",
  });
  const filtered = query
    ? mergeAndFilterCartridges({
        builtIn: activeCatalogState.builtIn,
        published: activeCatalogState.published,
        query,
      })
    : allMerged;
  renderCartridgeList(
    activeCatalogState.sys,
    filtered,
    activeCatalogState.framingParams,
    activeCatalogState.onLoadEntry,
    allMerged.length,
  );
}

async function loadLocalFile(bytes, filename) {
  if (!activeSystem || !activeAdapter) {
    setStatus("Console adapter is not ready yet.", "degraded");
    return;
  }
  if (CHIP8_SYSTEMS.has(activeSystem.systemId) && supportMode === "degraded" && degradedReason?.includes("chip8-web.wasm")) {
    setStatus(`Cannot load local CHIP-8 file in degraded preview: ${degradedReason}`, "degraded");
    return;
  }
  stopRunLoop();
  debuggerController.clearHit();
  const loadId = (activeLoadSeq += 1);
  const loadStart = performance.now();

  const res = await loadLocalCartridgeWithAdapter({
    adapter: activeAdapter,
    bytes,
    filename,
    sys: activeSystem,
  });
  if (loadId !== activeLoadSeq) return;
  if (!res.ok) {
    supportMode = "degraded";
    degradedReason = `local upload failed: ${res.reason}`;
    setStatus(`Local cartridge rejected: ${res.reason}`, "degraded");
    renderDiagnostics();
    refreshDebuggerPanel(true);
    return;
  }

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
  refreshDebuggerPanel(true);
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
  const profileSpec = CHIP8_PROFILES.find((p) => p.id === sys.profileId) || CHIP8_PROFILES[0];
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
  activeAdapter = adapter;

  const publishedCarts = await fetchPublishedCartridges(sys.systemId, requestedAppId);
  if (seq !== switchSeq) return;

  const builtInCatalogCarts = smokeEntry ? [smokeEntry, ...allArchiveCarts] : allArchiveCarts;
  const allCatalogCarts = mergeAndFilterCartridges({
    builtIn: builtInCatalogCarts,
    published: publishedCarts,
    query: "",
  });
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
    stopRunLoop();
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
      if (!romUrl) {
        supportMode = "degraded";
        degradedReason = `no ROM path configured for '${entry.cartridgeId}'`;
        setStatus(degradedReason, "degraded");
        renderDiagnostics();
        return;
      }
      romEntry = { ...entry, url: romUrl };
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

    const loadRes = adapter.load(romBytes, {
      cartId: entry.cartridgeId,
      profileId: sys.profileId,
    });
    if (seq !== switchSeq || loadId !== activeLoadSeq) return;
    if (!loadRes || loadRes.ok === false) {
      supportMode = "degraded";
      degradedReason = `load failed: ${loadRes?.code || "load_failed"}`;
      setStatus(`ROM load failed: ${loadRes?.reason || loadRes?.code || "load_failed"}`, "degraded");
      renderFrameToDom();
      renderDiagnostics();
      return;
    }

    const tGuest0 = performance.now();
    if (sys.systemId === "superchip" && romBytes.byteLength <= 128 && typeof adapter.step === "function") {
      adapter.step(10);
    } else {
      adapter.runFrame({ force: true });
    }
    lastGuestMs = performance.now() - tGuest0;
    lastColdLaunchMs = performance.now() - loadStart;

    activeCartEntry = entry;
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
    refreshDebuggerPanel(true);
  };

  const onLoadChip8Entry = (entry) => loadChip8Cart(entry, entry?.sha256 || null);
  activeCatalogState = {
    sys,
    builtIn: builtInCatalogCarts,
    published: publishedCarts,
    framingParams,
    onLoadEntry: onLoadChip8Entry,
  };
  renderCartridgeList(sys, displayedCarts, framingParams, onLoadChip8Entry, allCatalogCarts.length);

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
    return {
      ...spec,
      title: match?.title || spec.title,
      sha256: match?.sha256 || null,
      spdx: match?.spdx || sys.license.spdx,
      url: `/try/platforms/fixtures/${dirName}/${spec.file}`,
    };
  });

  const publishedCarts = await fetchPublishedCartridges(sys.systemId, requestedAppId);
  const cartEntries = mergeAndFilterCartridges({
    builtIn: builtInEntries,
    published: publishedCarts,
    query: "",
  });

  if (seq !== switchSeq) return;

  const mod = await importAdapterModule(sys);
  const coreOpts = await fetchCoreBytes(sys.systemId);
  if (seq !== switchSeq) return;

  const adapter = coreOpts ? mod.createAdapter(coreOpts) : mod.createAdapter();
  activeAdapter = adapter;

  const loadCart = async (entry, expectedShaPrefix = null) => {
    stopRunLoop();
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
    const loadRes = await adapter.load(romBytes, {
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
    let frameRes = adapter.runFrame();
    if (frameRes && frameRes.ok === true && frameRes.completed === false) {
      frameRes = adapter.runFrame();
    }
    lastGuestMs = performance.now() - tGuest0;
    lastColdLaunchMs = performance.now() - loadStart;
    lastFrameMs = lastGuestMs;
    activeCartEntry = entry;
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
    refreshDebuggerPanel(true);
  };

  const onLoadStandardEntry = (entry) => loadCart(entry, entry?.sha256 || null);
  activeCatalogState = {
    sys,
    builtIn: builtInEntries,
    published: publishedCarts,
    framingParams,
    onLoadEntry: onLoadStandardEntry,
  };
  renderCartridgeList(sys, cartEntries, framingParams, onLoadStandardEntry, cartEntries.length);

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
    ? "ID/Roc App Platform"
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
  const nonPlatformNotice = "Not an ID/Roc app platform (promotion requires #21467 conformance).";
  let scope;
  if (rocAppPlatform) {
    scope = rawScope || "Verified ID/Roc app execution platform (#21467).";
  } else if (rawScope) {
    const trailingNoticeSuffixRe =
      /not an ID\/Roc app(?: execution)? platform(?:\s{0,32}\([^()]{0,256}#21467[^()]{0,256}\))?$/i;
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

  // Persist save for outgoing console before tearing down.
  if (activeAdapter && activeSystem?.capabilities?.save) {
    try {
      const snap = activeAdapter.snapshot();
      if (snap && snap.ok && snap.envelope) {
        saveStore.put(snap.envelope);
      }
      activeAdapter.pause();
      activeAdapter.eject();
    } catch {
      // Ignore teardown errors when switching consoles.
    }
  }

  activeSystem = sys;
  activeAdapter = null;
  activeCartEntry = null;
  activeCartDigest = null;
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
  setStatus(`Loading ${sys.displayName}…`, "supported");
  renderDiagnostics();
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
    refreshDebuggerPanel(true);
  }
}

function stepOnce() {
  if (!activeAdapter) return;
  debuggerController.clearHit();
  const t0 = performance.now();
  const res =
    activeSystem?.capabilities?.stepMode === "instruction" && typeof activeAdapter.step === "function"
      ? activeAdapter.step()
      : activeAdapter.runFrame();
  lastGuestMs = performance.now() - t0;
  renderFrameToDom();
  lastFrameMs = lastGuestMs + (lastRenderMs || 0);
  if (res && res.ok === false) {
    setStatus(`Execution paused: ${res.reason || res.code || "halted"}`, "degraded");
    stopRunLoop();
  }
  const bpHit = debuggerController.checkBreakpointHit(activeAdapter);
  if (bpHit.hit) {
    stopRunLoop();
    if (typeof activeAdapter.pause === "function") {
      activeAdapter.pause();
    }
    setStatus(
      `Breakpoint hit at ${formatHexAddress(bpHit.pc)} on ${activeSystem?.displayName || "console"}.`,
      supportMode,
    );
  }
  renderDiagnostics();
  refreshDebuggerPanel(true);
}

function wireControls() {
  $("btn-run")?.addEventListener("click", () => {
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
    const hz = Math.max(1, Math.min(60, activeSystem?.limits?.targetHz || 60));
    runningTimer = setInterval(() => {
      if (!activeAdapter || document.hidden) return;
      const t0 = performance.now();
      const res = activeAdapter.runFrame();
      lastGuestMs = performance.now() - t0;
      renderFrameToDom();
      lastFrameMs = lastGuestMs + (lastRenderMs || 0);
      if (res && res.ok === false) {
        stopRunLoop();
        setStatus(`Execution paused: ${res.reason || res.code || "halted"}`, "degraded");
        renderDiagnostics();
        refreshDebuggerPanel(true);
        return;
      } else if (res && (res.halted === true || res.records?.halted === true)) {
        stopRunLoop();
        setStatus(`Execution halted on ${activeSystem?.displayName || "console"}.`, supportMode);
        renderDiagnostics();
        refreshDebuggerPanel(true);
        return;
      }

      const bpHit = debuggerController.checkBreakpointHit(activeAdapter);
      if (bpHit.hit) {
        stopRunLoop();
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
      refreshDebuggerPanel(false);
    }, Math.round(1000 / hz));
    setStatus(`Running ${activeSystem?.displayName || "console"} at ${hz} Hz.`, supportMode);
    refreshDebuggerPanel(true);
  });

  $("btn-pause")?.addEventListener("click", () => {
    stopRunLoop();
    if (activeAdapter && typeof activeAdapter.pause === "function") {
      activeAdapter.pause();
    }
    setStatus(`Paused ${activeSystem?.displayName || "console"}.`, supportMode);
    renderDiagnostics();
    refreshDebuggerPanel(true);
  });

  $("btn-step")?.addEventListener("click", () => {
    stopRunLoop();
    stepOnce();
  });

  $("btn-reset")?.addEventListener("click", () => {
    stopRunLoop();
    debuggerController.clearHit();
    if (!activeAdapter || typeof activeAdapter.resetSameRom !== "function") return;
    const res = activeAdapter.resetSameRom();
    if (res && res.ok === false) {
      setStatus(`Reset refused: ${res.reason || res.code}`, "degraded");
    } else {
      if (CHIP8_SYSTEMS.has(activeSystem?.systemId)) {
        if (
          activeSystem?.systemId === "superchip" &&
          Number.isInteger(activeCartEntry?.sizeBytes) &&
          activeCartEntry.sizeBytes <= 128 &&
          typeof activeAdapter.step === "function"
        ) {
          activeAdapter.step(10);
        } else {
          activeAdapter.runFrame({ force: true });
        }
      } else {
        activeAdapter.runFrame();
      }
      renderFrameToDom();
      setStatus(`Reset ${activeCartEntry?.title || activeSystem?.displayName} (same ROM).`, supportMode);
    }
    renderDiagnostics();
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
    refreshDebuggerPanel(true);
  });

  $("btn-eject")?.addEventListener("click", () => {
    stopRunLoop();
    debuggerController.clearHit();
    if (activeAdapter && typeof activeAdapter.eject === "function") {
      activeAdapter.eject();
    }
    activeCartEntry = null;
    activeCartDigest = null;
    updateActiveAppBanner(null);
    renderFrameToDom();
    setStatus(`Ejected cartridge from ${activeSystem?.displayName || "console"}.`, supportMode);
    renderDiagnostics();
    refreshDebuggerPanel(true);
  });

  $("btn-toggle-debugger")?.addEventListener("click", () => {
    debuggerController.toggleOpen();
    refreshDebuggerPanel(true);
  });

  $("cartridge-search")?.addEventListener("input", () => {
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
      const buf = await file.arrayBuffer();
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

  if (!parsed.ok) {
    supportMode = "degraded";
    degradedReason = parsed.reason;
    setStatus(`Invalid console route: ${parsed.reason}`, "degraded");
    renderDiagnostics();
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
  void maybeShowFirstLoadNotice({
    container: $("first-load-notice-mount"),
    sys: activeSystem,
    cartEntry: activeCartEntry,
    onOpenNotices: () => {
      $("notices-mount")?.scrollIntoView?.({ behavior: "smooth", block: "start" });
    },
  });
  document.body.dataset.state = "ready";

  window.addEventListener("popstate", () => {
    const next = resolveRouteFromLocation();
    if (next.ok) {
      void activateSystem(
        next.value.systemId,
        next.value.slug,
        next.value.sha256Prefix,
        next.framingParams,
        next.value.appId,
      );
    }
  });
}

if (typeof document !== "undefined" && typeof window !== "undefined") {
  void boot();
}
