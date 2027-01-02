import { installIDLinks } from "../community/id-open.mjs";
import { inspectPerson, personBadge, personLabel } from "../community/people.mjs";
import { personID } from "../player/club/identity.mjs";
import { presenceClient } from "../community/presence.mjs";
import { retryAfter, watchReads } from "../community/refresh.mjs";
import { hasOverride, withTarget } from "../community/target.mjs";
import { midway } from "../player/midway.mjs";
import { portable } from "../player/saves.mjs";
import { commandPad } from "../player/commands.mjs";
import { boardGames, boardHints } from "../player/boards.mjs";
import { classics } from "../player/club/classics.mjs";
import { WebWasmApp } from "./runtime.mjs";
import { accountDialog, manageIDs, signOut, approveAndroid, approveSameMachineLink, openSameMachineApprovalListener } from "./account.mjs";
import { GENRE_CATALOG, publicationUsage, publishForm, putRelease } from "./publish.mjs";
import { revealCovers, showScreens } from "./showcase.mjs";
import { getSharedAudio } from "../community/audio.mjs";
import {
  COLLECTIONS_STORAGE_KEY,
  MAX_COLLECTION_ITEMS,
  MAX_COLLECTIONS,
  addToCollection,
  createCollection,
  decodeCollectionObject,
  decodeCollectionShareFragment,
  encodeCollectionShareFragment,
  exportPortableSaves,
  importPortableSaves,
  removeFromCollection,
} from "./collections.mjs";
import {
  buildHaystack,
  buildIndex as buildSearchIndex,
  createSearchCombobox,
  fuse as fuseSearchResults,
  isIdShortcut,
  isSafeResultUrl,
  search as runCatalogSearch,
  suggest as suggestCatalog,
} from "./search.mjs";
import { isFirstLoadNoticeHidden, setFirstLoadNoticeHidden, showWebNoticeToast } from "../platforms/first-load-notice.mjs";
import { buildRegistryFallbackNotices, loadNotices, renderNoticesDom } from "../platforms/notices-panel.mjs";
import { bindSidebarToggle, loadLayoutPrefs, saveLayoutPrefs } from "../src/ui-layout-prefs.mjs";
import {
  DEFAULT_BOARD_ID,
  VERIFICATION_TIERS,
  computeKda,
  computeWinRate,
  formatMetricValue,
  getBoardSpec,
  isPoolExcludedScope,
  isValidAppScope,
  isValidBoardId,
  isVerifiedTier,
  listBoardSpecs,
  normalizeVerificationTier,
} from "../src/board-specs.mjs";

const $ = selector => document.querySelector(selector);
$("#theme-prefs")?.addEventListener("click",async()=>{
  try {
    const {openAppearance}=await import("../community/appearance.mjs");
    openAppearance();
  } catch (error) { report(error); }
});
function el(tag, content, cls) {
  const node = document.createElement(tag);
  if (content != null) node.textContent = content;
  if (cls) node.className = cls;
  return node;
}
function button(label, action, id, cls) {
  const b = el("button",label,cls);
  b.type = "button";
  if (id) b.id = id;
  b.onclick = async () => {
    b.disabled = true;
    try { await action(); } catch (e) { report(e); }
    finally { b.disabled = false; }
  };
  return b;
}
function safeHttpUrl(raw) {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (!trimmed || !isSafeResultUrl(trimmed) || trimmed.startsWith("/")) return null;
  try {
    const parsed = new URL(trimmed);
    return (parsed.protocol === "https:" || parsed.protocol === "http:") && !parsed.username && !parsed.password
      ? parsed
      : null;
  } catch {
    return null;
  }
}
function safeLocalLaunch(raw) {
  if (typeof raw !== "string") return "";
  const trimmed = raw.trim();
  if (!trimmed.startsWith("/") || !isSafeResultUrl(trimmed)) return "";
  try {
    const parsed = new URL(trimmed, location.href);
    return parsed.origin === location.origin ? trimmed : "";
  } catch {
    return "";
  }
}
function link(label, url) {
  const a = el("a",label);
  const raw = typeof url === "string" ? url : "";
  const resolved = raw.startsWith("?") ? withTarget(community ? raw+"&community=1" : raw) : raw;
  if (resolved && !resolved.startsWith("#")) {
    try {
      const parsed = new URL(resolved, location.href);
      if ((parsed.protocol !== "https:" && parsed.protocol !== "http:") || parsed.username || parsed.password) {
        return a;
      }
      a.href = resolved;
      if (parsed.origin !== location.origin) {
        a.target = "_blank";
        a.rel = "noopener noreferrer";
      }
    } catch {
      return a;
    }
  } else if (resolved) {
    a.href = resolved;
  }
  return a;
}
const MAX_NATIVE_B64_BYTES = 8 * 1024 * 1024;
async function tryNativeDownload({ url, blob, filename, mime } = {}) {
  const bridge = typeof window !== "undefined" ? window.idNativeDownload : null;
  if (!bridge) return false;
  try {
    if (url && typeof bridge.downloadUrl === "function") {
      const abs = new URL(url, location.href);
      if (abs.origin !== location.origin) return false;
      return Boolean(await bridge.downloadUrl(abs.href, filename || "", mime || ""));
    }
    if (blob && typeof bridge.saveBase64 === "function") {
      if (blob.size > MAX_NATIVE_B64_BYTES) return false;
      const bytes = new Uint8Array(await blob.arrayBuffer());
      let bin = "";
      for (let i = 0; i < bytes.length; i += 0x8000) {
        bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
      }
      return Boolean(await bridge.saveBase64(btoa(bin), filename || "download", mime || blob.type || "application/octet-stream"));
    }
  } catch (err) {
    console.warn("native download fallback:", err);
    return false;
  }
  return false;
}
function report(error) {
  const out = $("#modal").open ? $("#form-error") : $("#player").open ? $("#playing") : $("#notice");
  (out || $("#notice")).textContent = error.message;
}
const community = new URL(location.href).searchParams.get("community") === "1";
let accounts = false, hasCommunity = false;
async function api(command, signal, query = windowQuery) {
  const params = new URLSearchParams(!command && data?.window ? query : {});
  if (community) params.set("community", "1");
  const url = params.size ? "./api?" + params : "./api";
  const res = await fetch(url, command ? {
    method:"POST", referrerPolicy:"same-origin", headers:{"content-type":"application/json"}, body:JSON.stringify(command),
    keepalive:command.op === "leave" || command.op === "open",
  } : {cache:"no-store",signal});
  signal?.throwIfAborted();
  if (!command && !signal) hasCommunity = res.headers.get("X-Launchpad-Curation") === "enabled";
  if (!command && !signal) accounts = res.headers.get("X-Launchpad-Accounts") === "passkeys";
  if (!res.ok) {
    const detail = await res.json().catch(()=>null);
    throw Object.assign(new Error(detail?.error || "Store unavailable"),{retryAfterMs:retryAfter(res)});
  }
  if (command?.op === "download") return res.blob();
  const response = await res.json();
  if (!command && res.headers.get("x-private-publication-allowances") === "1") {
    response.privateAllowances = true;
  }
  if (!command && res.headers.get("x-launchpad-publication-allowances") === "1") {
    response.publicAllowances = true;
  }
  return response;
}
async function apiGet(params, signal) {
  const search = new URLSearchParams();
  if (community) search.set("community", "1");
  for (const [k, v] of Object.entries(params || {})) {
    if (v != null && v !== "") search.set(k, String(v));
  }
  const qs = search.toString();
  const res = await fetch(qs ? "./api?" + qs : "./api", { cache: "no-store", signal });
  signal?.throwIfAborted();
  if (!res.ok) {
    const detail = await res.json().catch(() => null);
    throw Object.assign(new Error(detail?.error || "Store unavailable"), { retryAfterMs: retryAfter(res) });
  }
  return res.json();
}
let app, data, visible, tab = "all", session;
let saved = new Set();
const key = () => "launchpad/" + data.actor.id + (community ? "/community" : "");
let pins = new Map(), localSaves = new Set(), shelf = "saved", generation = 0;
let memoryOnly = false;
const rooms = new Map();
let directoryState, publisher = "", activeGenre = "", activeTopic = "", activeTag = "", activeMechanic = "";
function libraryState() {
  pins = new Map((data.library || []).map(row=>[row.id,row]));
  if (!memoryOnly) {
    try { localSaves = new Set(JSON.parse(localStorage.getItem(key()) || "[]")); }
    catch { memoryOnly = true; }
  }
  saved = new Set([...pins.keys(),...localSaves]);
}
function updated(x) {
  const pin = pins.get(x.id);
  return pin && (pin.version !== x.version || pin.digest !== x.sha256);
}
function onShelf(x) {
  if (shelf === "device") return !x.hidden && hasCopy(x);
  if (shelf === "following") return !x.hidden && data.following.includes(x.namespace);
  if (shelf === "published") return data.namespaces.includes(x.namespace);
  return shelf === "updates" ? updated(x) : saved.has(x.id);
}
async function bookmark(x, keep) {
  const owner = data.actor.id;
  const localOnly = localSaves.has(x.id) && !pins.has(x.id);
  if (!data.actor.guest && (keep || !localOnly)) {
    const result = await api({op:"bookmark", owner, id:x.id, saved:keep, version:x.version, digest:x.sha256});
    if (data.actor.id !== owner) return;
    if (keep) pins.set(x.id,{id:x.id,version:result.version,digest:result.digest});
    else pins.delete(x.id);
    data.library = [...pins.values()].sort((a,b)=>a.id<b.id?-1:1);
  }
  // A guest uses their private device backup. Signed-in bookmarks follow their active account.
  if (data.actor.guest && keep) localSaves.add(x.id);
  else localSaves.delete(x.id);
  generation++;
  saved = new Set([...pins.keys(),...localSaves]);
  try {
    localStorage.setItem(key(),JSON.stringify([...localSaves]));
    if (data.actor.guest) globalThis.idSaveChanged?.("app",key());
  }
  catch {
    memoryOnly = true;
    if (data.actor.guest || localOnly) report(new Error("Device storage unavailable. This change lasts for this tab."));
  }
  browse(x.id);
}
function roomLink(href, id) {
  const url = new URL(withTarget(href),location.href);
  if (rooms.has(id)) url.searchParams.set("room",rooms.get(id));
  return url.href;
}
// Alias and version lookups run for every search result and local save.
let indexed, namesById, versions;
function indexCatalog() {
  if (indexed === data) return;
  indexed = data;
  namesById = new Map();
  for (const [name,id] of Object.entries(data.aliases)) {
    if (!namesById.has(id)) namesById.set(id,[]);
    namesById.get(id).push(name);
  }
  versions = new Map(data.listings.filter(x=>x.namespace==="id").map(x=>[x.id,x.version]));
}
function aliases(item) {
  indexCatalog();
  return namesById.get(item.id) ?? [];
}
// Group namespaces are public names. Keep personal account keys for
// filtering and publication, out of labels inside clickable cards.
function publisherName(id, interactive=false) {
  if (!personID(id)) return id === "u-"+"0".repeat(64) ? "Member" : id;
  const viewer = data.actor.guest ? null : data.actor.id;
  return interactive ? personBadge(id,viewer,"store") : personLabel(id,viewer,"store");
}
function selected() {
  const current = app.snapshot();
  return visible.find(x=>x.id === current);
}
const send = command => app.update(1,command);

// Draw common catalog symbols at both card and banner scale. These
// paths are bundled UI assets. Publisher text never becomes SVG markup.
const symbols = {
  windward:"M24 6v21H9L24 6z M28 13l10 14H28z M6 31h36l-6 7H13z M6 41q4 3 9 0t9 0 9 0 9 0",
  "summit-circuit":"M6 21 17 7l6 9 7-9 12 14 M10 30l5-9h18l5 9v8H10z M10 29h28 M15 34h3m12 0h3 M14 38v3m20-3v3",
  "powder-gates":"M25 9a3 3 0 1 0 6 0a3 3 0 1 0-6 0 M26 15l-10 8 12 4-9 7m7-19 6 8 8 1 M21 19l-12-1m0 0L5 29 M7 31l29 10q4 1 6-2",
  "skyline-roll":"M17 15a8 8 0 1 0 16 0a8 8 0 1 0-16 0 M24 10q-4 2-3 6 M4 32l15-6h14l11 6H28L17 42H5l12-10z",
  irc:"M12 10h24q4 0 4 4v14q0 4-4 4H23l-10 7v-7h-1q-4 0-4-4V14q0-4 4-4Z M16 21h1m7 0h1m7 0h1",
  forums:"M8 10h26v18H19l-7 5v-5H8z M15 16h12m-12 6h7 M40 19v16h-4v5l-8-5h-5",
  vault:"M13 8h21q4 0 4 4v26H14q-4 0-4-4V12q0-4 3-4Z M11 34q0-4 4-4h23 M17 8v22 M23 15h9 M23 21h6",
  chess:"M12 39h25l-2-5H14z M17 30l8-10-9 4-5-5 10-9V6l7 3q9 4 6 21 M21 15h1",
  graph:"M9 21a4 4 0 1 0 8 0a4 4 0 1 0-8 0 M26 12a4 4 0 1 0 8 0a4 4 0 1 0-8 0 M29 34a4 4 0 1 0 8 0a4 4 0 1 0-8 0 M17 19l9-5m5 2 2 14m-4 2-13-9",
  timers:"M11 26a13 13 0 1 0 26 0a13 13 0 1 0-26 0 M20 7h8m-4 0v6m0 6v7l5 3m4-13 4-4",
  "cal-personal":"M9 12h30v26H9z M9 19h30 M16 9v6m16-6v6 M17 26h1m6 0h1m6 0h1m-15 6h1m6 0h1",
  checklist:"M10 13l3 3 6-7m4 4h15 M10 24l3 3 6-7m4 4h15 M10 35l3 3 6-7m4 4h15",
  notebook:"M12 8h25v32H12z M9 15h6m-6 9h6m-6 9h6 M21 15h10m-10 6h6",
  "tic-tac-toe":"M19 9v30m10-30v30M9 19h30M9 29h30 M11 11l5 5m-5 0 5-5 M31 34a3 3 0 1 0 6 0a3 3 0 1 0-6 0",
  "calc-graph":"M9 24h30M24 9v30 M9 35q4 0 9-14t12 5 10-14",
  "file-explorer":"M8 13h12l4 5h16v18H8zM9 23h30",
  "sprite-studio":"M8 8h32v32H8z M16 8v32M24 8v32M32 8v32M8 16h32M8 24h32M8 32h32",
  sketch:"M11 37l2-8 19-19 6 6-19 19z M28 14l6 6M24 37h14",
};

const STORE_GENRE_SET = new Set(GENRE_CATALOG);
// BEGIN_GENRE_ARTWORK_HELPERS
const ARTWORK_GENRE_SLUG_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const ARTWORK_PROTO_KEYS = new Set(["__proto__", "constructor", "prototype", "toString", "valueOf", "hasOwnProperty"]);
const DEFAULT_GENRE_ICON_URL = "/try/store/cabinet-icons/genres/default.svg";

const SAFE_MEDIA_RESIZE_SRC_RE = /^\/try\/store\/(?:screenshots|demos|cabinet-icons)\/[a-zA-Z0-9][a-zA-Z0-9._/-]{0,191}$/;
const SAFE_MEDIA_RESIZE_DIM_RE = /^[1-9]\d{0,3}$/;

function isSafeTryIconUrl(raw) {
  if (typeof raw !== "string" || !raw.startsWith("/try/") || /[\s?#\0\\]/.test(raw)) return false;
  return raw.split("/").slice(1).every(seg => seg.length > 0 && seg !== "." && seg !== "..");
}

function isSafeTryMediaResizeUrl(raw) {
  if (typeof raw !== "string" || !raw.startsWith("/try/media/resize?")) return false;
  if (/[\s\x00-\x1f\x7f"'<>\\#]/.test(raw)) return false;
  let parsed;
  try {
    parsed = new URL(raw, "https://launchpad.local");
  } catch {
    return false;
  }
  if (parsed.origin !== "https://launchpad.local" || parsed.pathname !== "/try/media/resize" || parsed.hash) {
    return false;
  }
  for (const key of parsed.searchParams.keys()) {
    if (key !== "src" && key !== "w" && key !== "h") return false;
  }
  const src = parsed.searchParams.get("src") || "";
  if (!src || src.includes("..") || src.includes("//") || src.includes("\\") || src.includes("%") || src.includes("?") || src.includes("#")) {
    return false;
  }
  if (!isSafeTryIconUrl(src) || !SAFE_MEDIA_RESIZE_SRC_RE.test(src)) return false;
  const w = parsed.searchParams.get("w");
  const h = parsed.searchParams.get("h");
  if (!w && !h) return false;
  if (w !== null && !SAFE_MEDIA_RESIZE_DIM_RE.test(w)) return false;
  if (h !== null && !SAFE_MEDIA_RESIZE_DIM_RE.test(h)) return false;
  return true;
}

function resolvePrimaryGenreSlug(item, genreSet) {
  const candidate = typeof item?.primaryGenre === "string" && item.primaryGenre.trim()
    ? item.primaryGenre.trim()
    : (Array.isArray(item?.genres) && typeof item.genres[0] === "string" ? item.genres[0].trim() : "");
  if (
    candidate.length >= 1 &&
    candidate.length <= 32 &&
    ARTWORK_GENRE_SLUG_RE.test(candidate) &&
    !ARTWORK_PROTO_KEYS.has(candidate) &&
    (!genreSet || genreSet.has(candidate))
  ) {
    return candidate;
  }
  return "default";
}

function genreFallbackIconUrl(item, genreSet) {
  return "/try/store/cabinet-icons/genres/" + resolvePrimaryGenreSlug(item, genreSet) + ".svg";
}

function artworkIconCandidates(item, genreSet) {
  if (!item || item.hidden) return [];
  const urls = [];
  const pushUnique = candidate => {
    if (candidate && !urls.includes(candidate)) urls.push(candidate);
  };
  if (isSafeTryIconUrl(item.cabinetIcon)) pushUnique(item.cabinetIcon);
  pushUnique(genreFallbackIconUrl(item, genreSet));
  pushUnique(DEFAULT_GENRE_ICON_URL);
  return urls;
}

function appendArtworkIconChain(art, item, glyph, createEl, genreSet) {
  const candidates = artworkIconCandidates(item, genreSet);
  if (!candidates.length) {
    art.append(createEl("b", glyph));
    return art;
  }
  const icon = createEl("img", null, "cabinet-icon");
  icon.alt = "";
  icon.referrerPolicy = "no-referrer";
  icon.loading = "lazy";
  let idx = 0;
  icon.src = candidates[idx];
  icon.onerror = () => {
    idx++;
    if (idx < candidates.length) {
      icon.src = candidates[idx];
      return;
    }
    icon.remove();
    art.append(createEl("b", glyph));
  };
  art.append(icon);
  return art;
}
function resolveStoreProgressiveMedia(item, { normalizeUrl, genreSet } = {}) {
  const norm = typeof normalizeUrl === "function"
    ? (u => normalizeUrl(u) || "")
    : (u => (isSafeTryIconUrl(u) || isSafeTryMediaResizeUrl(u) ? u : ""));
  if (!item || item.hidden) {
    return {
      thumb32: "", mid64: "", hi128: "", screenshot: "", firstFrame: "",
      demoMp4: "", demoGif: "", image: "", cabinetIcon: "",
      genreFallback: DEFAULT_GENRE_ICON_URL,
      initialSrc: "", upgradeQueue: [], fallbackChain: [], poster: "", detailChain: [],
    };
  }
  const mt = item.mediaTiers && typeof item.mediaTiers === "object" ? item.mediaTiers : null;
  const thumb32 = norm(mt?.thumb32 ?? mt?.["32"] ?? item.thumb32);
  const mid64 = norm(mt?.mid64 ?? mt?.["64"] ?? item.mid64);
  const hi128 = norm(mt?.hi128 ?? mt?.["128"] ?? item.hi128);
  const screenshot = norm(item.screenshot ?? mt?.source);
  const firstDemoFrame = Array.isArray(item.demoFrames) ? norm(item.demoFrames[0]) : "";
  const firstFrame = screenshot || firstDemoFrame || hi128 || mid64 || thumb32 || "";
  const demoMp4 = norm(item.demoMp4);
  const demoGif = norm(item.demoGif);
  const image = norm(item.image);
  const cabinetIcon = norm(item.cabinetIcon);
  const genreFallback = genreFallbackIconUrl(item, genreSet);
  const dedupe = list => list.filter((u, i, a) => u && a.indexOf(u) === i);
  const hasCardRaster = Boolean(thumb32 || mid64 || hi128 || screenshot || firstDemoFrame);
  const initialSrc = hasCardRaster
    ? (thumb32 || cabinetIcon || firstFrame || screenshot || image)
    : "";
  const upgradeQueue = hasCardRaster
    ? dedupe([mid64, hi128, screenshot]).filter(u => u !== initialSrc)
    : [];
  const fallbackChain = hasCardRaster
    ? dedupe([initialSrc, firstFrame, screenshot, mid64, hi128, cabinetIcon, genreFallback, DEFAULT_GENRE_ICON_URL])
    : [];
  const poster = screenshot || firstFrame || hi128 || mid64 || image || "";
  const hasDetailMedia = Boolean(demoMp4 || demoGif || screenshot || firstDemoFrame || image || hi128 || mid64 || thumb32);
  const detailChain = hasDetailMedia
    ? dedupe([demoGif, screenshot, firstFrame, hi128, mid64, thumb32, image, cabinetIcon, genreFallback, DEFAULT_GENRE_ICON_URL])
    : [];
  return {
    thumb32, mid64, hi128, screenshot, firstFrame,
    demoMp4, demoGif, image, cabinetIcon, genreFallback,
    initialSrc, upgradeQueue, fallbackChain, poster, detailChain,
  };
}

function bindArtworkMediaFallback(art, image, { small, mediaChain, screenshotUrl, demoGifUrl, upgradeQueue = [] }) {
  let mediaIdx = 0;
  let showingDemoGif = false;
  let demoGifBroken = false;
  let currentStaticSrc = mediaChain[0] || "";
  let currentTierRank = 0;
  let upgradeStarted = false;
  image.src = currentStaticSrc;

  const rankOfUrl = url => {
    if (!url) return -1;
    if (screenshotUrl && url === screenshotUrl) return upgradeQueue.length + 1;
    const idx = Array.isArray(upgradeQueue) ? upgradeQueue.indexOf(url) : -1;
    if (idx >= 0) return idx + 1;
    return url === mediaChain[0] ? 0 : -1;
  };

  const startProgressiveUpgrades = () => {
    if (!small || upgradeStarted || mediaIdx !== 0 || !Array.isArray(upgradeQueue) || !upgradeQueue.length) return;
    upgradeStarted = true;
    let step = 0;
    const advance = () => {
      if (mediaIdx !== 0 || step >= upgradeQueue.length) return;
      const nextUrl = upgradeQueue[step++];
      const nextRank = rankOfUrl(nextUrl);
      if (!nextUrl || nextUrl === currentStaticSrc || (nextRank >= 0 && nextRank <= currentTierRank)) {
        advance();
        return;
      }
      if (typeof Image === "function") {
        const loader = new Image();
        loader.onload = () => {
          if (mediaIdx !== 0 || (nextRank >= 0 && nextRank <= currentTierRank)) return;
          currentStaticSrc = nextUrl;
          if (nextRank >= 0) currentTierRank = nextRank;
          if (!showingDemoGif && image.isConnected !== false) {
            image.src = nextUrl;
          }
          advance();
        };
        loader.onerror = () => {
          advance();
        };
        loader.src = nextUrl;
      } else {
        if (mediaIdx !== 0 || (nextRank >= 0 && nextRank <= currentTierRank)) return;
        currentStaticSrc = nextUrl;
        if (nextRank >= 0) currentTierRank = nextRank;
        if (!showingDemoGif && image.isConnected !== false) {
          image.src = nextUrl;
        }
        advance();
      }
    };
    advance();
  };

  if (small && Array.isArray(upgradeQueue) && upgradeQueue.length) {
    image.onload = () => {
      if (mediaIdx === 0 && !showingDemoGif) {
        startProgressiveUpgrades();
      }
    };
  }

  image.onerror = () => {
    if (small && showingDemoGif) {
      showingDemoGif = false;
      demoGifBroken = true;
      const restore = currentStaticSrc || screenshotUrl;
      if (restore) {
        image.src = restore;
        return;
      }
    }
    mediaIdx += 1;
    if (mediaIdx < mediaChain.length) {
      currentStaticSrc = mediaChain[mediaIdx];
      const fallbackRank = rankOfUrl(currentStaticSrc);
      if (fallbackRank > currentTierRank) currentTierRank = fallbackRank;
      image.src = currentStaticSrc;
      return;
    }
    image.remove();
  };
  if (small && demoGifUrl && demoGifUrl !== screenshotUrl) {
    const showGif = () => {
      if (!image.isConnected || demoGifBroken) return;
      showingDemoGif = true;
      image.src = demoGifUrl;
    };
    const showStatic = () => {
      if (!image.isConnected) return;
      showingDemoGif = false;
      image.src = currentStaticSrc || screenshotUrl;
    };
    art.addEventListener?.("mouseenter", showGif);
    art.addEventListener?.("mouseleave", showStatic);
  }
}

function appendDetailVideoPreview(art, { demoMp4Url, posterUrl, fallbackChain, screenshotUrl, demoGifUrl, createEl }) {
  const video = createEl("video", null, "detail-video-preview");
  video.autoplay = true;
  video.loop = true;
  video.muted = true;
  video.playsInline = true;
  video.setAttribute?.("autoplay", "");
  video.setAttribute?.("loop", "");
  video.setAttribute?.("muted", "");
  video.setAttribute?.("playsinline", "");
  if (posterUrl) {
    video.poster = posterUrl;
    video.setAttribute?.("poster", posterUrl);
  }
  const source = createEl("source");
  source.src = demoMp4Url;
  source.type = "video/mp4";
  source.setAttribute?.("src", demoMp4Url);
  source.setAttribute?.("type", "video/mp4");
  video.append(source);
  let fellBack = false;
  const fallbackToImage = () => {
    if (fellBack) return;
    fellBack = true;
    video.onerror = null;
    source.onerror = null;
    video.remove?.();
    if (Array.isArray(fallbackChain) && fallbackChain.length) {
      const img = createEl("img", null, "detail-media-preview");
      img.alt = "";
      img.referrerPolicy = "no-referrer";
      img.loading = "lazy";
      bindArtworkMediaFallback(art, img, {
        small: false,
        mediaChain: fallbackChain,
        screenshotUrl,
        demoGifUrl,
      });
      art.append(img);
    }
  };
  video.onerror = fallbackToImage;
  source.onerror = fallbackToImage;
  art.append(video);
  return video;
}
// END_GENRE_ARTWORK_HELPERS

function safeArtworkMediaUrl(raw) {
  return safeHttpUrl(raw)?.href || (isSafeTryIconUrl(raw) || isSafeTryMediaResizeUrl(raw) ? raw : "");
}

function artwork(item, small = false) {
  const art = el("div",null,"art " + (item.namespace === "id" ? item.id : "release"));
  if (item.namespace === "id" && item.id !== "flight") {
    const tone = Array.from(String(item.id ?? "")).reduce((n,c)=>n*31+c.charCodeAt(0),0) % 8;
    art.classList.add("tone"+tone);
  }
  art.setAttribute("aria-hidden","true");
  if (small && isGame(item)) art.dataset.preview = item.id;
  const media = resolveStoreProgressiveMedia(item, {
    normalizeUrl: safeArtworkMediaUrl,
    genreSet: STORE_GENRE_SET,
  });
  if (!small && !item.hidden && media.demoMp4) {
    appendDetailVideoPreview(art, {
      demoMp4Url: media.demoMp4,
      posterUrl: media.poster,
      fallbackChain: media.detailChain,
      screenshotUrl: media.screenshot,
      demoGifUrl: media.demoGif,
      createEl: el,
    });
  } else if (!small && !item.hidden && media.detailChain.length) {
    const image = el("img", null, "detail-media-preview");
    image.alt = "";
    image.referrerPolicy = "no-referrer";
    image.loading = "lazy";
    bindArtworkMediaFallback(art, image, {
      small: false,
      mediaChain: media.detailChain,
      screenshotUrl: media.screenshot,
      demoGifUrl: media.demoGif,
    });
    art.append(image);
  } else if (small && !item.hidden && media.fallbackChain.length) {
    const image = el("img", null, "card-media-preview");
    image.alt = "";
    image.referrerPolicy = "no-referrer";
    image.loading = "lazy";
    bindArtworkMediaFallback(art, image, {
      small: true,
      mediaChain: media.fallbackChain,
      screenshotUrl: media.screenshot || media.firstFrame,
      demoGifUrl: media.demoGif,
      upgradeQueue: media.upgradeQueue,
    });
    art.append(image);
  }
  if (item.id !== "flight" && !Object.hasOwn(symbols,item.id) && item.id !== "cloud-cobbler") {
    const marks = {"bill-split":"÷","recipe-scaler":"½","savings-goal":"◎","unit-price":"¢","sale-price":"%","trip-cost":"↝","shift-hours":"◷","floor-pack":"▤","drive-time":"↦","power-cost":"ϟ","focus-blocks":"◴","reading-pace":"◫","print-fit":"▣","paint-plan":"◩","table-workshop":"▦",peers:"⇄","web-wasm":"{ }"};
    const glyph = marks[item.id] || Array.from(String(item.title ?? ""))[0]?.toUpperCase() || "?";
    return appendArtworkIconChain(art, item, glyph, el, STORE_GENRE_SET);
  }
  // A deterministic landscape with a curved flight path across the sun.
  const svg = (tag,attrs) => {
    const n = document.createElementNS("http://www.w3.org/2000/svg",tag);
    for (const [key,value] of Object.entries(attrs)) n.setAttribute(key,value);
    return n;
  };
  const view = svg("svg",{viewBox:small ? "340 0 320 320" : "0 0 900 320",preserveAspectRatio:"xMidYMid slice"});
  if (item.id === "cloud-cobbler") {
    view.setAttribute("viewBox",small ? "290 0 320 320" : "0 0 900 320");
    art.classList.add("sky");
    view.append(svg("circle",{cx:475,cy:132,r:93,fill:"#ffdf9f"}));
    for (const [x,y,s,fill] of [[55,83,1,"#c3bbee"],[225,146,0.5,"#ddd6ff"],[690,94,0.82,"#ebd7ff"],
      [312,214,1.5,"#fff9e3"],[615,214,1.5,"#fff9e3"],[166,263,1.7,"#cdc0fc"],[770,250,1.4,"#cdc0fc"]]) {
      view.append(svg("path",{fill,d:"M-78 0 A26 26 0 0 1-46-37 A41 41 0 0 1 30-48 A33 33 0 0 1 77 0Z",
        transform:"translate("+x+" "+y+") scale("+s+")"}));
    }
    view.append(svg("path",{d:"M372 134 Q460 251 557 134",stroke:"#ffe36a","stroke-width":10,
      "stroke-dasharray":"10 15","stroke-linecap":"round",fill:"none"}));
    view.append(svg("path",{d:"M346 109v-46m0 0 38 13-38 13",stroke:"#552d58","stroke-width":7,fill:"#f4745c","stroke-linejoin":"round"}));
  } else if (Object.hasOwn(symbols,item.id)) {
    view.setAttribute("viewBox","0 0 48 48");
    view.setAttribute("preserveAspectRatio","xMidYMid meet");
    view.append(svg("path",{d:symbols[item.id],fill:"none",stroke:"#fff","stroke-width":2.3,
      "stroke-linecap":"round","stroke-linejoin":"round"}));
  } else {
    view.append(svg("circle",{cx:550,cy:148,r:104,fill:"#fff0af"}));
    for (const [fill,d] of [
      ["#ba7979","M0 160 120 122 260 189 402 144 540 216 690 174 900 214"],
      ["#645479","M0 184 170 232 278 195 422 241 625 197 830 105 900 125"],
      ["#313756","M0 179 170 212 290 253 482 265 710 230 900 168"],
      ["#182538","M0 209 260 287 590 308 900 220"]
    ]) view.append(svg("path",{fill,d:d+" V320 H0Z"}));
    for (let i=0;i<52;i++) {
      const x=102+((i*137)%700), y=130+Math.sin(x/115)*48+Math.cos(i*21)*37;
      view.append(svg("path",{fill:"#182233",d:"M-14 -5 Q-5 -6 0 -1 Q5 -8 15 -6 Q5 -4 0 3 Q-6 -3 -14 -5",
        transform:"translate("+x+" "+y+") rotate("+Math.sin(i)*28+") scale("+(0.25+(i%8)*0.11)+")"}));
    }
  }
  art.append(view);
  return art;
}

// BEGIN_CATEGORY_TREE_HELPERS
// Data-driven category tree derived from listing taxonomy (namespace, kind,
// category, primaryGenre/genres, topics) with minimal non-packaged hosted/fixture sets.
const LEGACY_GAME_GENRES = new Set([
  "action", "adventure", "arcade", "arena", "bbs-door", "beat-em-up", "board",
  "bullet-heaven", "card", "casino", "casual", "cozy", "deckbuilder",
  "deduction", "dice", "dungeon-crawler", "economy", "falling-sand",
  "fighting", "idle", "incremental", "indie", "interactive-fiction",
  "maze", "mmorpg", "party", "pinball", "platformer", "precision-platformer",
  "programming", "puzzle", "racing", "rhythm", "roguelike", "rpg",
  "sailing", "sandbox", "shmup", "shooter", "simulation", "sports", "stealth",
  "stealth-puzzle", "strategy", "survival", "tabletop", "tactics",
  "tower-defense", "trivia", "word",
]);
const FIXTURE_APP_IDS = new Set(["burrow", "colony", "cells", "orbit"]);
const HOSTED_GAME_IDS = new Set(["driftline", "garden", "signal-loom"]);

const ARCADE_ACTION_GENRES = new Set([
  "arcade", "action", "action-roguelike", "arena", "beat-em-up", "bullet-heaven",
  "casual", "fighting", "maze", "pinball", "platformer",
  "precision-platformer", "racing", "rhythm", "sailing", "shmup", "shooter",
  "sports", "survivors-like",
]);
const PUZZLE_LOGIC_GENRES = new Set([
  "deduction", "interactive-fiction", "language", "logic", "match-3",
  "mystery", "puzzle", "stealth-puzzle", "trivia", "word",
]);
const TABLETOP_CARD_GENRES = new Set([
  "board", "card", "casino", "dice", "party", "push-your-luck", "tabletop",
]);
const SIMULATION_GENRES = new Set([
  "automation", "falling-sand", "sandbox", "simulation",
]);
const HOME_EVERYDAY_TOPICS = new Set(["home-diy", "cooking", "garden", "crafts", "health", "travel"]);
const DEV_TECH_TOPICS = new Set(["dev", "electronics", "networking", "security", "science"]);
const NOTES_WORK_TOPICS = new Set(["productivity", "time", "education", "text"]);
const MEDIA_REF_TOPICS = new Set(["media", "reference"]);

function listingTopics(x) {
  return Array.isArray(x?.topics) ? x.topics : [];
}
function listingPrimaryGenre(x) {
  if (typeof x?.primaryGenre === "string" && x.primaryGenre) return x.primaryGenre;
  if (Array.isArray(x?.genres) && typeof x.genres[0] === "string") return x.genres[0];
  return "";
}
function hasAnyTopic(x, set) {
  return listingTopics(x).some(t => set.has(t));
}
function isLegacyGameFallback(x) {
  return (
    x?.category == null &&
    x?.qualityTier !== "utility" &&
    x?.playStyle !== "tool" &&
    LEGACY_GAME_GENRES.has(listingPrimaryGenre(x))
  );
}
const DATA_GAME_CATEGORIES = new Set([
  "game", "simulation",
  "arcade-action", "puzzle-logic", "tabletop-cards", "simulations", "strategy-roguelikes",
]);
const DATA_TOOL_CATEGORIES = new Set([
  "utility", "tool", "tools", "finance", "home-everyday",
  "dev-electronics", "notes-productivity", "reference-tools", "viewers-media",
]);
const normCategoryToken = v => (typeof v === "string" ? v.trim().toLowerCase().replace(/[\s_]+/g, "-") : "");
const PLATFORM_LISTING_KINDS = new Set(["platform", "id-roc-platform", "roc-app-platform"]);
const CARTRIDGE_MACHINE_LISTING_KINDS = new Set(["cartridge-machine"]);
const FIXTURE_LISTING_KINDS = new Set(["fixture-subset", "fixture"]);
const NON_APP_LISTING_KINDS = new Set([
  ...PLATFORM_LISTING_KINDS,
  ...CARTRIDGE_MACHINE_LISTING_KINDS,
  ...FIXTURE_LISTING_KINDS,
]);
function listingTaxonomyTokens(x) {
  if (!x || typeof x !== "object") return [];
  return [
    normCategoryToken(x.kind),
    normCategoryToken(x.runtimeKind),
    normCategoryToken(x.programKind),
    normCategoryToken(x.leaderboardSupport?.reason),
  ].filter(Boolean);
}
function isPlatformCategoryListing(x) {
  return listingTaxonomyTokens(x).some(t => PLATFORM_LISTING_KINDS.has(t));
}
function isCartridgeMachineCategoryListing(x) {
  return listingTaxonomyTokens(x).some(t => CARTRIDGE_MACHINE_LISTING_KINDS.has(t));
}
function isFixtureCategoryListing(x) {
  if (!x || typeof x !== "object") return false;
  if (listingTaxonomyTokens(x).some(t => FIXTURE_LISTING_KINDS.has(t))) return true;
  return typeof x.id === "string" && FIXTURE_APP_IDS.has(x.id.trim().toLowerCase());
}
function isNonAppListing(x) {
  if (!x || typeof x !== "object") return true;
  return listingTaxonomyTokens(x).some(t => NON_APP_LISTING_KINDS.has(t));
}
function isOfficialIdListing(x) {
  return Boolean(x && typeof x === "object" && x.namespace === "id");
}
function isOfficialPlatformListing(x) {
  return isOfficialIdListing(x) && isPlatformCategoryListing(x);
}
function isOfficialCartridgeMachineListing(x) {
  return (
    isOfficialIdListing(x) &&
    !isPlatformCategoryListing(x) &&
    isCartridgeMachineCategoryListing(x)
  );
}
function isOfficialFixtureSubsetListing(x) {
  return (
    isOfficialIdListing(x) &&
    !isPlatformCategoryListing(x) &&
    !isCartridgeMachineCategoryListing(x) &&
    listingTaxonomyTokens(x).some(t => FIXTURE_LISTING_KINDS.has(t))
  );
}
function matchesBrowseTab(tab, x, isSaved = false, isFeatured = false) {
  if (!x || typeof x !== "object") return false;
  if (tab === "all") return true;
  if (tab === "featured") return Boolean(isFeatured);
  if (tab === "platform") return isOfficialPlatformListing(x);
  if (tab === "machine") return isOfficialCartridgeMachineListing(x);
  if (tab === "saved") return Boolean(isSaved);
  return false;
}
function isRawGameListing(x, isRacing) {
  if (!x || typeof x !== "object") return false;
  if (x.namespace !== "id") return false;
  if (isNonAppListing(x) || isFixtureCategoryListing(x)) return false;
  if (isRacing) return true;
  if (typeof x.id === "string" && HOSTED_GAME_IDS.has(x.id.trim().toLowerCase())) return true;
  if (DATA_GAME_CATEGORIES.has(x.category)) return true;
  return isLegacyGameFallback(x);
}

const CATEGORY_TREE = Object.freeze([
  Object.freeze({
    id: "community",
    label: "Community",
    group: "Community",
    isGameGroup: false,
    match: x => !x || typeof x !== "object" || x.namespace !== "id",
  }),
  Object.freeze({
    id: "platforms",
    label: "Platforms",
    group: "Platforms",
    isGameGroup: false,
    match: x => isPlatformCategoryListing(x),
  }),
  Object.freeze({
    id: "cartridge-machines",
    label: "Cartridge machines",
    group: "Cartridge machines",
    isGameGroup: false,
    match: x => isCartridgeMachineCategoryListing(x),
  }),
  Object.freeze({
    id: "examples-fixtures",
    label: "Examples & Fixtures",
    group: "Examples & Fixtures",
    isGameGroup: false,
    match: x => isFixtureCategoryListing(x),
  }),
  Object.freeze({
    id: "arcade-action",
    label: "Arcade & Action",
    group: "Games",
    isGameGroup: true,
    match: (x, isRacing) => isRawGameListing(x, isRacing) && (isRacing || ARCADE_ACTION_GENRES.has(listingPrimaryGenre(x))),
  }),
  Object.freeze({
    id: "puzzle-logic",
    label: "Puzzle & Logic",
    group: "Games",
    isGameGroup: true,
    match: (x, isRacing) => isRawGameListing(x, isRacing) && PUZZLE_LOGIC_GENRES.has(listingPrimaryGenre(x)),
  }),
  Object.freeze({
    id: "tabletop-cards",
    label: "Tabletop & Cards",
    group: "Games",
    isGameGroup: true,
    match: (x, isRacing) => isRawGameListing(x, isRacing) && TABLETOP_CARD_GENRES.has(listingPrimaryGenre(x)),
  }),
  Object.freeze({
    id: "simulations",
    label: "Simulations & Sandboxes",
    group: "Games",
    isGameGroup: true,
    match: (x, isRacing) => isRawGameListing(x, isRacing) && (
      x.category === "simulation" ||
      x.category === "simulations" ||
      SIMULATION_GENRES.has(listingPrimaryGenre(x)) ||
      (Array.isArray(x.genres) && (x.genres.includes("simulation") || x.genres.includes("sandbox")) && x.id === "garden")
    ),
  }),
  Object.freeze({
    id: "strategy-roguelikes",
    label: "Strategy & Roguelikes",
    group: "Games",
    isGameGroup: true,
    match: (x, isRacing) => isRawGameListing(x, isRacing),
  }),
  Object.freeze({
    id: "social",
    label: "Social",
    group: "Social",
    isGameGroup: false,
    match: x => x.category === "social" || (listingPrimaryGenre(x) === "social" && !DATA_TOOL_CATEGORIES.has(x.category)),
  }),
  Object.freeze({
    id: "viewers-media",
    label: "Viewers & Media",
    group: "Viewers",
    isGameGroup: false,
    match: x => (typeof x.id === "string" && x.id.endsWith("-viewer")) || listingTopics(x)[0] === "media",
  }),
  Object.freeze({
    id: "finance",
    label: "Finance & Money",
    group: "Tools",
    isGameGroup: false,
    match: x => listingTopics(x)[0] === "finance",
  }),
  Object.freeze({
    id: "home-everyday",
    label: "Home, Cooking & Travel",
    group: "Tools",
    isGameGroup: false,
    match: x => HOME_EVERYDAY_TOPICS.has(listingTopics(x)[0]),
  }),
  Object.freeze({
    id: "dev-electronics",
    label: "Dev & Electronics",
    group: "Tools",
    isGameGroup: false,
    match: x => DEV_TECH_TOPICS.has(listingTopics(x)[0]) || listingPrimaryGenre(x) === "dev-tool",
  }),
  Object.freeze({
    id: "notes-productivity",
    label: "Notes & Productivity",
    group: "Tools",
    isGameGroup: false,
    match: x => NOTES_WORK_TOPICS.has(listingTopics(x)[0]) || listingPrimaryGenre(x) === "productivity",
  }),
  Object.freeze({
    id: "reference-tools",
    label: "Reference & Utilities",
    group: "Tools",
    isGameGroup: false,
    match: x => MEDIA_REF_TOPICS.has(listingTopics(x)[0]) || hasAnyTopic(x, HOME_EVERYDAY_TOPICS) || hasAnyTopic(x, DEV_TECH_TOPICS) || hasAnyTopic(x, NOTES_WORK_TOPICS),
  }),
  Object.freeze({
    id: "tools",
    label: "Tools",
    group: "Tools",
    isGameGroup: false,
    match: () => true,
  }),
]);

function categoryNode(x, isRacing = false) {
  for (const node of CATEGORY_TREE) {
    if (node.match(x, isRacing)) return node;
  }
  return CATEGORY_TREE[CATEGORY_TREE.length - 1];
}

const LEGACY_CATEGORY_SLUG_ALIASES = Object.freeze({
  viewers: "Viewers & Media",
  tools: "Tools",
});

function resolveDirectoryCategorySlug(rawSlug, availableOptions) {
  const slug = typeof rawSlug === "string" ? rawSlug.trim().toLowerCase() : "";
  if (!slug || !Array.isArray(availableOptions)) return "";
  const direct = availableOptions.find(label => label.toLowerCase().replace(/[^a-z0-9]+/g, "-") === slug);
  if (direct) return direct;
  const byNodeId = CATEGORY_TREE.find(n => n.id === slug);
  if (byNodeId && availableOptions.includes(byNodeId.label)) return byNodeId.label;
  if (Object.hasOwn(LEGACY_CATEGORY_SLUG_ALIASES, slug)) {
    const aliased = LEGACY_CATEGORY_SLUG_ALIASES[slug];
    if (availableOptions.includes(aliased)) return aliased;
  }
  return "";
}
// END_CATEGORY_TREE_HELPERS
function category(x) {
  return categoryNode(x, racing(x)).label;
}
function categoryGroup(x) {
  return categoryNode(x, racing(x)).group;
}
function isGameCategory(x) {
  return categoryNode(x, racing(x)).isGameGroup;
}
// A playable example can appear in both Games and Examples & Fixtures.
// Runtime samples and cartridge machines remain separate from ID apps.
function isGame(x) {
  if (x.hidden) return false;
  const section = category(x);
  return isGameCategory(x) || (section === "Examples & Fixtures" && x.kind === "app" &&
    (x.category === "game" || x.category === "simulation"));
}
const keywords = new Map([
  ["sprite-studio","pixel sprites palette animation kenney paint frame editor skins tiles"],
  ["sale-price","discount tax checkout savings price shopping"],
  ["trip-cost","drive road trip travel car gas gasoline miles fuel cost petrol mileage"],
  ["shift-hours","time clock work shifts night overtime timesheet break"],
  ["floor-pack","flooring room coverage waste tile boxes home"],
  ["drive-time","trip driver travel distance stops speed eta arrival"],
  ["power-cost","energy electricity appliance watts rate bill kilowatt hours"],
  ["focus-blocks","time study breaks schedule plan work sessions"],
  ["reading-pace","book plan library reading days pages finish"],
  ["print-fit","photo image print crop pixels fit dpi paper size"],
  ["paint-plan","home project gallons room walls paint area cans coats coverage"],
  ["driftline","live realtime real-time cooperative racing slalom boat touch gamepad iroh peers p2p cloudflare multiplayer offline"],
  ["sky-courier","drift haven trading ships companions pet barter market visit rooms lighthouse beacon cargo dock"],
  ["signal-loom","rotate grid tiles light constellation star puzzle daily challenges game night"],
  ["crew-calls","group availability calendar scheduling friends RSVP poll gaming time zones meeting game night"],
  ["table-workshop","spreadsheet table CSV TSV JSON rows columns clean duplicates filter convert import export"],
  ["unit-price","shopping store groceries bargain compare packs price per ounce"],
  ["savings-goal","budget money expenses savings planner"],
  ["peers","compare merge backups differences p2panda willow signed transfer"],
  ["irc","irc chat relay messaging messages channels rooms instant messenger"],
  ["vault","obsidian vault zk notes markdown backlinks linked notes"],
  ["forums","phpbb bb forum forums discussions bulletin board threads topics"],
  ["graph","connections graph sharing public collections"],
  ["sheets","spreadsheet formulas"], ["issue-board","tasks issues kanban"],
  ["photo-feed","photos pictures"], ["microblog","microblog feed"],
  ["cloud-cobbler","platformer puzzle bridge"],
  ["lantern-karts","racing go kart go-karts gokarts"],
  ["drift-salvage","arcade space"], ["switchback","arcade road"],
  ["lantern-lanes","bowling sports"], ["rune-caverns","dungeon crawler"],
  ["tide-merge","sliding tiles"], ["burrow-bell","tunnel chase"],
  ["volt-vault","platformer adventure"], ["comet-rally","circuit racing kart"],
  ["euchre-table","partnership trick taking"], ["quarry-four","alignment"],
  ["compass-flip","disc capture"], ["citadel-race","pawn race"],
  ["coral-casino","blackjack tournament"], ["summit-bluff","liars dice"],
  ["aurora-reach","wake rush live arcade rescue kraken sailing ships boats multiplayer crew ocean beacons lighthouse shared world cloudflare iroh p2p touch keyboard"],
  ["harbor-auction","sealed bids"], ["garden","online collective million shared flowers gardening"],
  ["light-trails","arcade multiplayer local 2 3 4 players"],
  ["crown-crossing","board pawns"], ["lantern-boxes","dots boxes"],
  ["pairs-parlor","memory matching cards"], ["pebble-sow","mancala"],
  ["orchard-eights","crazy eights"], ["pyramid-sun","solitaire cards"],
  ["crank-castle","co-op multiplayer platformer"],
  ["cal-personal","calendar"], ["cal-shared","calendar"],
]);
// Only the reviewed built-in releases have known controls and downloads.
// A publisher-supplied platform name never promises a hosted edition.
function offlineFile(x) {
  if (x.namespace !== "id") return "";
  if (midway.has(x.id) || classics.has(x.id)) return "ID-Midway.html";
  return ["ID-Everyday.html","ID-Tables.html","ID-Driftline.html"].includes(x.filename) ? x.filename : "";
}

// Reviewed browser routes only. A capability belongs to a particular mode,
// never to a transport, a publisher's prose or an entire mixed-mode app.
const modeNames = new Map([
  ["pure","Pure rules"], ["replay","Replay checked"], ["local","Local play or work"],
  ["host","Host ordered"], ["p2p","Peer to peer"], ["central","Centralized"],
  ["mesh","Decentralized mesh"], ["hybrid","Hybrid"], ["effects","Impure · external effects"],
]);
const sessions = new Map();
function review(id, version, launch, rows) {
  sessions.set(id,{version,launch,rows:rows.map(([title,modes,scope])=>({title,tags:modes.split(" "),scope}))});
}
review("driftline","1","/try/live/",[
  ["Solo","local pure replay","Your browser runs the rules. The replay file checks the exact result from the applied controls."],
  ["Paired tabs or Iroh","host p2p pure replay hybrid","The inviting browser orders inputs and can check its recording. Guests see snapshots and trust the host’s clock, input choices and connection events."],
  ["Cloudflare room","central effects","The server chooses the timing and inputs. Both pilots receive snapshots. Neither can independently check the complete run from those frames."],
]);
review("aurora-reach","0.3.0","/try/reach/",[
  ["Last Rescue","local pure replay","The logbook runs a completed voyage’s commands again to recover its score."],
  ["Wake Rush","local","Your browser runs the arcade game. A checkpoint lets you resume. It supplies no proof of the moves."],
  ["Free sail · Beacon Sprint","local pure replay hybrid","Replay checks your own 240 Hz run. It covers neither other boats nor the shared lamps. The simulation rate says nothing about network frequency."],
  ["Free sail · Cloudflare","central effects","Cloudflare stores shared lights and distributes nearby positions. Sailors can jump to a location. Trust the service and participants for public progress."],
  ["Free sail · Iroh","p2p mesh effects","Crew members spread lights between neighbors without a single referee. Crews can split and lose in-memory progress. A peer’s report cannot prove a route."],
]);
review("garden","1","/try/player/?app=garden",[
  ["Shared plots","central effects","Cloudflare decides harvest order, the daily reset and which edits persist. You see confirmed plots without the full sequence of players’ actions."],
]);
review("signal-loom","Bundled","/try/signal/",[
  ["Puzzle","local pure","A board number reproduces the puzzle. A challenge link contains no solution or score."],
  ["Drift Haven relay","central replay hybrid effects","Only when you post, the server replays up to 150 turns. Players rely on it for the board, ranking and awards."],
]);
for (const id of ["connect-four","tic-tac-toe","mancala","go","reversi","farkle","backgammon","light-trails","paddle-ball"]) {
  review(id,"0.1.0","/try/player/?app="+id,[
    ["Pair tabs or Iroh","host p2p pure replay hybrid","The host picks the seed and orders commands. Both browsers apply them and compare checksums. Resume checks a bounded round. A match cannot prove a fair seed or that the host accepted every input."],
  ]);
}
for (const id of ["checklist","vault","notebook"]) {
  review(id,"0.1.0","/try/player/?app="+id,[
    ["Device copy","local","Launchpad keeps a local copy while you work. A checkpoint captures the current state without a complete edit log."],
    ["Private backup","central hybrid effects","Launchpad saves locally and backs up to Cloudflare by default. Private graph links and hashes check the saved bytes. Restoring a revision cannot establish authorship."],
  ]);
}
for (const id of ["forums","irc"]) {
  review(id,"0.1.0","/try/player/?app="+id,[
    ["Public room","central effects","Posting writes to a shared service. You rely on the server for ordering, moderation and access to history. Local drafts stay separate."],
  ]);
}
review("sprite-studio","0.1.0","/try/sprites/",[
  ["Drawing and publishing","local hybrid effects","Draw on this device. Cloudflare keeps private backups by default. Publishing separately creates a shared object."],
]);
function sessionRows(x) {
  const known = sessions.get(x.id);
  return known && x.namespace==="id" && x.name===x.id && x.kind==="app" && !x.hidden &&
    x.version===known.version && x.launch===known.launch && x.sha256===null ? known.rows : [];
}
const modeFilters = [...modeNames].map(([key,label])=>
  [label,"@"+key,x=>sessionRows(x).some(row=>row.tags.includes(key))]);

// Match the actual launch and download routes. A publisher can advertise
// support for a platform without offering an in-browser session here.
const availability = [
  ["Touch games","@touch",touchGame],
  ["Browser apps","@browser",x=>x?.namespace==="id" && x.launch && !isNonAppListing(x)],
  ["Offline HTML","@offline",x=>!!offlineFile(x)],
  ["Platform previews","@example",x=>isOfficialPlatformListing(x)],
  ["Cartridge machines","@machine",x=>isOfficialCartridgeMachineListing(x)],
  ["Publisher sites","@site",x=>Boolean(x) && x.namespace!=="id" && x.launch],
  ["Download only","@download",x=>!x?.launch],
];
function platformDisplayName(host) {
  return Object.hasOwn(otherHosts, host) ? otherHosts[host] : host;
}
function platformOptions() {
  const menu = $("#platform"), before = menu.value;
  const modes = el("optgroup"), platforms = el("optgroup");
  modes.label = "Availability";
  platforms.label = "Platforms";
  for (const [label,value,matches] of availability) {
    if (data.listings.some(matches)) modes.append(new Option(label,value));
  }
  const seenLabels = new Map();
  for (const host of [...new Set(data.listings.flatMap(x => asArray(x?.platforms).filter(p => typeof p === "string")))]) {
    const label = platformDisplayName(host);
    if (!seenLabels.has(label)) seenLabels.set(label, label);
  }
  for (const label of [...seenLabels.keys()].sort())
    platforms.append(new Option(label,"host:"+label));
  const reviews = el("optgroup");
  reviews.label = "Session and trust";
  for (const [label,value,test] of modeFilters)
    if (data.listings.some(test)) reviews.append(new Option(label,value));
  menu.replaceChildren(new Option("All platforms",""),modes,reviews,platforms);
  if ([...menu.options].some(option=>option.value===before)) menu.value = before;
}

// BEGIN_SEARCH_HELPERS
const SEMANTIC_DEBOUNCE_MS = 200;
const SEMANTIC_TIMEOUT_MS = 1500;
const ATLAS_DEBOUNCE_MS = 400;
const ATLAS_TIMEOUT_MS = 12000;

let cachedSearchIndex = null;
let cachedAdminSearchIndex = null;
let cachedSearchListings = null;
let cachedSearchCount = -1;
let openIdShortcut = null;
let headerCombobox = null;
let directoryCombobox = null;

const semanticSurfaceState = {
  header: { query: "", results: null, timer: null, controller: null },
  directory: { query: "", results: null, timer: null, controller: null },
};

function searchContext() {
  return {
    keywords,
    aliases,
    sessionRows,
    modeNames,
    category,
    offlineFile,
    touchGame,
    racing,
    isGameHost: (x) => x.namespace === "id" && (midway.get(x.id) || classics.get(x.id)),
  };
}

function getSearchIndex(includeHidden = false) {
  const listings = Array.isArray(data?.listings) ? data.listings : [];
  if (cachedSearchListings !== listings || cachedSearchCount !== listings.length) {
    cachedSearchIndex = null;
    cachedAdminSearchIndex = null;
    cachedSearchListings = listings;
    cachedSearchCount = listings.length;
  }
  if (includeHidden) {
    if (!cachedAdminSearchIndex) {
      cachedAdminSearchIndex = buildSearchIndex(listings, { ...searchContext(), includeHidden: true });
    }
    return cachedAdminSearchIndex;
  }
  if (!cachedSearchIndex) {
    cachedSearchIndex = buildSearchIndex(listings, searchContext());
  }
  return cachedSearchIndex;
}

function matches(x, query) {
  if (!query) return true;
  const trimmed = String(query).trim().normalize("NFC").toLowerCase();
  if (!trimmed) return true;
  const haystack = buildHaystack(x, searchContext());
  return trimmed.split(/\s+/).every(word => haystack.includes(word));
}

function sanitizeSemanticResults(raw) {
  if (!Array.isArray(raw)) return [];
  const out = [];
  const seen = new Set();
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const id = typeof item.id === "string" ? item.id.trim() : "";
    const score = Number(item.score);
    if (!id || !Number.isFinite(score) || seen.has(id)) continue;
    seen.add(id);
    out.push({ id, score });
  }
  return out;
}

function rankCatalogQuery(candidates, query, surfaceKey, emptyComparator) {
  const trimmed = String(query ?? "").trim();
  if (!trimmed) return [...candidates].sort(emptyComparator);
  const normKey = trimmed.normalize("NFC").toLowerCase();
  const includeHidden = candidates.some(
    x => Boolean(x?.hidden || x?.private || (typeof x?.visibility === "string" && x.visibility.trim().toLowerCase() === "private")),
  );
  const index = getSearchIndex(includeHidden);
  const allowed = new Set(candidates.map(x => x.id));
  const candidateSet = new Set(candidates);
  const localHits = runCatalogSearch(index, trimmed, {
    filter: x => allowed.has(x.id),
    includeHidden,
  });
  const sem = semanticSurfaceState[surfaceKey];
  if (sem && sem.query === normKey && Array.isArray(sem.results) && sem.results.length > 0) {
    const semClean = sanitizeSemanticResults(sem.results);
    const fused = fuseSearchResults(localHits, semClean, 60, index);
    return fused.filter(hit => hit.listing && candidateSet.has(hit.listing)).map(hit => hit.listing);
  }
  return localHits.map(hit => hit.listing).filter(Boolean);
}

function cancelSemanticSearch(surfaceKey) {
  const keys = surfaceKey ? [surfaceKey] : Object.keys(semanticSurfaceState);
  for (const key of keys) {
    const state = semanticSurfaceState[key];
    if (!state) continue;
    if (state.timer !== null) {
      clearTimeout(state.timer);
      state.timer = null;
    }
    if (state.controller) {
      try { state.controller.abort(); } catch {}
      state.controller = null;
    }
    state.query = "";
    state.results = null;
  }
}

function canSearchAtlas() {
  return Boolean(data?.actor && !data.actor.guest && !hasOverride(new URL(location.href).searchParams));
}

function clearIncompatibleAppFilters(item) {
  if (activeGenre && !matchesGenreFilter(item, activeGenre)) {
    activeGenre = "";
    if ($("#directory-genre")) $("#directory-genre").value = "";
    syncGenreUrl("");
  }
  let taxonomyCleared = false;
  if (typeof activeTopic === "string" && activeTopic && typeof matchesTopicFilter === "function" && !matchesTopicFilter(item, activeTopic)) {
    activeTopic = "";
    if ($("#directory-topic")) $("#directory-topic").value = "";
    if ($("#list-topic")) $("#list-topic").value = "";
    taxonomyCleared = true;
  }
  if (typeof activeTag === "string" && activeTag && typeof matchesTagFilter === "function" && !matchesTagFilter(item, activeTag)) {
    activeTag = "";
    if ($("#directory-tag")) $("#directory-tag").value = "";
    if ($("#list-tag")) $("#list-tag").value = "";
    taxonomyCleared = true;
  }
  if (typeof activeMechanic === "string" && activeMechanic && typeof matchesMechanicFilter === "function" && !matchesMechanicFilter(item, activeMechanic)) {
    activeMechanic = "";
    taxonomyCleared = true;
  }
  if (taxonomyCleared && typeof syncTaxonomyUrl === "function") {
    syncTaxonomyUrl();
  }
  if (activeMood && !matchesMood(item, activeMood)) {
    activeMood = "";
  }
}

function scheduleSemanticSearch(surfaceKey, rawQuery, onReady) {
  const state = semanticSurfaceState[surfaceKey];
  if (!state) return;
  cancelSemanticSearch(surfaceKey);
  const trimmed = String(rawQuery ?? "").trim();
  if (!trimmed || trimmed.length < 2 || isIdShortcut(trimmed) || hasOverride(new URL(location.href).searchParams)) {
    return;
  }
  const normKey = trimmed.normalize("NFC").toLowerCase();
  state.query = normKey;
  state.results = null;
  state.timer = setTimeout(async () => {
    state.timer = null;
    if (state.query !== normKey) return;
    const controller = typeof AbortController === "function" ? new AbortController() : null;
    state.controller = controller;
    const timeoutId = controller ? setTimeout(() => { try { controller.abort(); } catch {} }, SEMANTIC_TIMEOUT_MS) : null;
    try {
      const res = await fetch("/try/store/api/semantic?q=" + encodeURIComponent(trimmed) + "&limit=20", {
        signal: controller?.signal,
        headers: { accept: "application/json" },
      });
      if (state.controller !== controller || state.query !== normKey) return;
      if (!res.ok) return;
      const body = await res.json();
      if (state.controller !== controller || state.query !== normKey) return;
      const cleaned = sanitizeSemanticResults(body?.results);
      if (cleaned.length > 0) {
        state.results = cleaned;
        onReady?.();
      }
    } catch {
      // Silent graceful fallback to local BM25 ranking when offline, 503, or timed out.
    } finally {
      if (timeoutId !== null) clearTimeout(timeoutId);
      if (state.controller === controller) state.controller = null;
    }
  }, SEMANTIC_DEBOUNCE_MS);
}

async function fetchAtlasSuggestions(query, signal) {
  if (!data?.actor || data.actor.guest || hasOverride(new URL(location.href).searchParams)) {
    return { results: [] };
  }
  const controller = typeof AbortController === "function" ? new AbortController() : null;
  const onAbort = () => { try { controller?.abort(); } catch {} };
  if (signal && controller) {
    if (signal.aborted) return { results: [] };
    signal.addEventListener("abort", onAbort, { once: true });
  }
  const timeoutId = controller ? setTimeout(() => { try { controller.abort(); } catch {} }, ATLAS_TIMEOUT_MS) : null;
  try {
    const res = await fetch("/try/store/api/atlas?q=" + encodeURIComponent(query) + "&limit=5", {
      credentials: "same-origin",
      signal: controller?.signal ?? signal,
      headers: { accept: "application/json" },
    });
    if (!res.ok) return { results: [] };
    const body = await res.json();
    return { results: Array.isArray(body?.results) ? body.results : [] };
  } catch {
    return { results: [] };
  } finally {
    if (timeoutId !== null) clearTimeout(timeoutId);
    if (signal && controller) signal.removeEventListener("abort", onAbort);
  }
}

function getComboboxSuggestions(query, surfaceKey, filterPredicate) {
  const index = getSearchIndex();
  const base = suggestCatalog(index, query, { appLimit: 6, filterLimit: 6, filter: filterPredicate });
  const sem = semanticSurfaceState[surfaceKey];
  const normKey = String(query ?? "").trim().normalize("NFC").toLowerCase();
  if (sem && sem.query === normKey && Array.isArray(sem.results) && sem.results.length > 0) {
    const catalogSet = new Set(entries());
    const semClean = sanitizeSemanticResults(sem.results);
    const fused = fuseSearchResults(base.apps, semClean, 60, index)
      .filter(hit => hit.listing && catalogSet.has(hit.listing) && (!filterPredicate || filterPredicate(hit.listing)))
      .slice(0, 6);
    return { apps: fused, filters: base.filters };
  }
  return base;
}

function applyComboboxFilter(filter, inDirectory) {
  if (!filter?.kind || !filter?.value) return;
  cancelSemanticSearch(inDirectory ? "directory" : "header");
  if (!inDirectory) {
    tab = "all";
    publisher = "";
  }
  if (filter.kind === "genre") {
    activeGenre = parseGenreParam("?genre=" + encodeURIComponent(filter.value));
    if ($("#directory-genre")) $("#directory-genre").value = activeGenre;
    syncGenreUrl(activeGenre);
    if (inDirectory) {
      $("#directory-search").value = "";
      renderDirectory();
    } else {
      $("#search").value = "";
    }
    browse();
    return;
  }
  if (filter.kind === "category") {
    if (inDirectory) {
      const select = $("#directory-category");
      const optionValues = [...select.options].map(o => o.value);
      const resolved = resolveDirectoryCategorySlug(filter.value, optionValues);
      const match = [...select.options].find(
        o =>
          o.value.toLowerCase() === filter.value.toLowerCase() ||
          categorySlug(o.value) === categorySlug(filter.value) ||
          (resolved && o.value === resolved),
      );
      if (match) select.value = match.value;
      $("#directory-search").value = "";
      renderDirectory();
    } else {
      $("#search").value = "";
      browse();
      openDirectory(categorySlug(filter.value));
    }
    return;
  }
  if (filter.kind === "mode") {
    const modeVal = filter.value.startsWith("@") ? filter.value : "@" + filter.value;
    if (inDirectory) {
      const select = $("#directory-mode");
      if ([...select.options].some(o => o.value === modeVal)) select.value = modeVal;
      $("#directory-search").value = "";
      renderDirectory();
    } else {
      const select = $("#platform");
      if ([...select.options].some(o => o.value === modeVal)) select.value = modeVal;
      $("#search").value = "";
      browse();
    }
    return;
  }
  // Topic, tag, or mechanic: integrate directly with M1 filter controls when available.
  if (filter.kind === "topic" && typeof parseTopicParam === "function") {
    const clean = parseTopicParam("?topic=" + encodeURIComponent(filter.value));
    if (clean) {
      activeTopic = clean;
      if ($("#directory-topic")) $("#directory-topic").value = activeTopic;
      if ($("#list-topic")) $("#list-topic").value = activeTopic;
      if (typeof syncTaxonomyUrl === "function") syncTaxonomyUrl();
      if (inDirectory) {
        $("#directory-search").value = "";
        renderDirectory();
        if (typeof directoryAddress === "function") directoryAddress();
      } else {
        $("#search").value = "";
      }
      browse();
      return;
    }
  }
  if (filter.kind === "tag" && typeof parseTagParam === "function") {
    const clean = parseTagParam("?tag=" + encodeURIComponent(filter.value));
    if (clean) {
      activeTag = clean;
      if ($("#directory-tag")) $("#directory-tag").value = activeTag;
      if ($("#list-tag")) $("#list-tag").value = activeTag;
      if (typeof syncTaxonomyUrl === "function") syncTaxonomyUrl();
      if (inDirectory) {
        $("#directory-search").value = "";
        renderDirectory();
        if (typeof directoryAddress === "function") directoryAddress();
      } else {
        $("#search").value = "";
      }
      browse();
      return;
    }
  }
  if (filter.kind === "mechanic" && typeof parseMechanicParam === "function") {
    const clean = parseMechanicParam("?mechanic=" + encodeURIComponent(filter.value));
    if (clean) {
      activeMechanic = clean;
      if (typeof syncTaxonomyUrl === "function") syncTaxonomyUrl();
      if (inDirectory) {
        $("#directory-search").value = "";
        renderDirectory();
        if (typeof directoryAddress === "function") directoryAddress();
      } else {
        $("#search").value = "";
      }
      browse();
      return;
    }
  }
  // Fallback for other filter kinds or non-slug values: click matching DOM chip if present, else search box.
  let domChip = null;
  if (/^[a-z]+$/.test(filter.kind)) {
    const escaped =
      typeof globalThis.CSS?.escape === "function"
        ? globalThis.CSS.escape(filter.value)
        : String(filter.value).replace(/["\\]/g, "\\$&");
    try {
      domChip = document.querySelector(`button[data-${filter.kind}="${escaped}"]`);
    } catch {
      domChip = null;
    }
  }
  if (domChip) {
    if (inDirectory) $("#directory-search").value = "";
    else $("#search").value = "";
    domChip.click();
    return;
  }
  if (inDirectory) {
    $("#directory-search").value = filter.value;
    renderDirectory();
  } else {
    $("#search").value = filter.value;
    browse();
  }
}

function openAtlasResult(item) {
  const raw = typeof item?.url === "string" ? item.url.trim() : "";
  if (!raw || /[\u0000-\u001f\u007f]/.test(raw)) return;
  if (raw.startsWith("/")) {
    if (raw.startsWith("//") || raw.includes("\\")) return;
    try {
      const resolved = new URL(raw, "https://same-origin.invalid");
      if (resolved.origin !== "https://same-origin.invalid") return;
    } catch {
      return;
    }
    location.assign(raw);
    return;
  }
  try {
    const parsed = new URL(raw);
    if ((parsed.protocol === "https:" || parsed.protocol === "http:") && !parsed.username && !parsed.password) {
      window.open(parsed.href, "_blank", "noopener,noreferrer");
    }
  } catch {}
}
// END_SEARCH_HELPERS
const directory = $("#directory");
const entries = () => data.listings.filter(x=>!x.hidden);
const categorySlug = label => label.toLowerCase().replace(/[^a-z0-9]+/g,"-");
// Share a filtered directory via the address bar. Keep the selected listing,
// community scope and all explicit destinations intact, including empty ones.
let addressTimer;
function directoryAddress() {
  const url = new URL(location.href);
  for (const key of ["apps","category","q","mode","genre","topic","tag","mechanic"]) url.searchParams.delete(key);
  if (directory.open) {
    const group = $("#directory-category").value;
    const query = $("#directory-search").value.trim();
    const rawGenre = $("#directory-genre") ? $("#directory-genre").value : activeGenre;
    const genre = parseGenreParam("?genre=" + encodeURIComponent(rawGenre || ""));
    const rawTopic = $("#directory-topic") ? $("#directory-topic").value : activeTopic;
    const topic = parseTopicParam("?topic=" + encodeURIComponent(rawTopic || ""));
    const rawTag = $("#directory-tag") ? $("#directory-tag").value : activeTag;
    const tag = parseTagParam("?tag=" + encodeURIComponent(rawTag || ""));
    const mechanic = parseMechanicParam("?mechanic=" + encodeURIComponent(activeMechanic || ""));
    url.searchParams.set("apps","1");
    if (group && group !== "copies") url.searchParams.set("category",categorySlug(group));
    if (query) url.searchParams.set("q",query);
    const mode = $("#directory-mode").value;
    if (mode) url.searchParams.set("mode",mode.slice(1));
    if (genre) url.searchParams.set("genre",genre);
    if (topic) url.searchParams.set("topic",topic);
    if (tag) url.searchParams.set("tag",tag);
    if (mechanic) url.searchParams.set("mechanic",mechanic);
  } else {
    if (activeGenre) url.searchParams.set("genre",activeGenre);
    if (activeTopic) url.searchParams.set("topic",activeTopic);
    if (activeTag) url.searchParams.set("tag",activeTag);
    if (activeMechanic) url.searchParams.set("mechanic",activeMechanic);
  }
  if (url.href !== location.href) history.replaceState(null,"",url);
}
// Directory discovery looks at key names only. A copy stays in the
// current browser profile even when the visitor signs out of Launchpad.
const copies = new Set(), activity = new Set();
const hasCopy = x=>x.namespace === "id" && copies.has(x.id);
const resumable = x=>x.namespace === "id" && !x.hidden && activity.has(x.id);
const openLabel = x=>resumable(x) ? "Resume" :
  isOfficialPlatformListing(x) ? "Preview" :
  isOfficialCartridgeMachineListing(x) ? "Open preview" :
  isOfficialFixtureSubsetListing(x) ? "Preview" :
  isGame(x) ? "Play" : "Open";
function scanCopies() {
  copies.clear();
  activity.clear();
  indexCatalog();
  try {
    // Activity and draft keys carry their own scope. Manual save keys
    // use the same prefix as the active private file cache.
    const scoped=globalThis.idSaveSuffix;
    const scope = scoped===undefined ? (data.actor.guest ? "local" : data.actor.id) : scoped.slice(1)||"local";
    const prefix=scoped ? "id-owner/v1"+scoped+"/" : "";
    for (const raw of Object.keys(localStorage)) {
      const activityKey = /^(?:id-activity|id[.]vault-draft|id[.]task-draft)\/v1\//.test(raw);
      if (!activityKey && !raw.startsWith(prefix)) continue;
      const key=activityKey ? raw : raw.slice(prefix.length);
      const workspace = key==="id.tables.workspace.v1" ? "table-workshop" :
        key.startsWith("id.vault-draft/v1/"+scope+"/") ? "vault" :
        key.startsWith("id.task-draft/v1/"+scope+"/") ? "checklist" : null;
      if (workspace) {
        activity.add(workspace);
        copies.add(workspace);
      }
      const current = /^(?:id-activity\/v1\/|id\.everyday\.workspace\.v1\.)([a-z0-9-]+)(?:\/(u-[a-f0-9]{64}))?$/.exec(key);
      if (current && (!key.startsWith("id-activity/") || (current[2] || "local")===scope)) {
        activity.add(current[1]);
        copies.add(current[1]);
      }
      const match = /^(?:id\.everyday\.v1\.|id\.player-save\/v1\/)([a-z0-9-]+)$/.exec(key);
      if (match) copies.add(match[1]);
      const legacy = /^id-midway\/v1\/([a-z0-9-]+)$/.exec(key);
      if (legacy) copies.add(legacy[1]);
      if (key.startsWith("id-progress/v1/") || /^id-midway\/v2\/[^/]+\/[^/]+\/[ABC]$/.test(key)) {
        const [, , appId, version] = key.split("/");
        if (version && versions.get(appId) === version)
          copies.add(appId);
      }
    }
  } catch { /* Storage is optional. */ }
}
// BEGIN_DISCOVERY_HELPERS
const SUPER_LAUNCH_RE = /^\/try\/(?:(?:player|reach|live|haven|realms|sprites|services|platforms|tables|crew|signal|flight|graph|peers|warehouse-sim)\/|#[a-z0-9-]+$|$)/;
const normDiscoveryToken = v => (typeof v === "string" ? v.trim().toLowerCase().replace(/[\s_]+/g, "-") : "");
const asArray = v => (Array.isArray(v) ? v : []);
const safeNum = v => {
  const n = typeof v === "number" ? v : (typeof v === "string" ? Number(v) : 0);
  return Number.isFinite(n) ? n : 0;
};
const NON_APP_KINDS = new Set([
  "platform",
  "cartridge-machine",
  "fixture-subset",
  "fixture",
  "id-roc-platform",
  "roc-app-platform",
]);
function isNonAppItem(x) {
  if (!x || typeof x !== "object") return true;
  return (
    NON_APP_KINDS.has(normDiscoveryToken(x.kind)) ||
    NON_APP_KINDS.has(normDiscoveryToken(x.runtimeKind)) ||
    NON_APP_KINDS.has(normDiscoveryToken(x.programKind)) ||
    NON_APP_KINDS.has(normDiscoveryToken(x.leaderboardSupport?.reason))
  );
}
const REPLAY_EXCLUDED_IDS = new Set([
  "pool", "super-backroom-pool", "backroom-pool", "super-pool",
  "pool-table", "backroom-pool-table", "super-pool-table", "super-backroom-pool-table",
]);
const POOL_DISC_FLAT = new Set([...REPLAY_EXCLUDED_IDS].map(id => id.replace(/-/g, "")));
const POOL_DISC_FAST_STRIP_RE = /[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]+/g;
const POOL_DISC_STRIP_RE = /[\p{M}\p{Cc}\p{Cf}\u00ad\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]+/gu;
const POOL_DISC_SEP_RE = /[\s_./\\:\-+\p{Pd}\u2043\u2212\u3002\uff61]+/gu;
function isPoolExcludedDiscoveryId(value) {
  if (typeof value !== "string") return false;
  if (typeof value.isWellFormed === "function" && !value.isWellFormed()) return true;
  const stripDisc = s => s.replace(POOL_DISC_FAST_STRIP_RE, "").replace(POOL_DISC_STRIP_RE, "");
  const normToken = s =>
    stripDisc(stripDisc(s.normalize("NFD")).normalize("NFKC"))
      .trim().toLowerCase().replace(POOL_DISC_SEP_RE, "-").replace(/^-+|-+$/g, "");
  const matchesToken = norm => REPLAY_EXCLUDED_IDS.has(norm) || POOL_DISC_FLAT.has(norm.replace(/-/g, ""));
  let text = stripDisc(value);
  for (let i = 0; i < 16 && text.includes("%"); i++) {
    try {
      const decoded = decodeURIComponent(text);
      if (decoded === text) break;
      text = stripDisc(decoded);
    } catch { break; }
  }
  if (text.includes("%")) return true;
  const fullNorm = normToken(text.replace(POOL_DISC_SEP_RE, "-").replace(/^-+|-+$/g, ""));
  if (matchesToken(fullNorm)) return true;
  const canonical = stripDisc(stripDisc(text.normalize("NFD")).normalize("NFKC"));
  if (/[/:\\]/.test(canonical)) {
    const parts = canonical.split(/[/:\\]+/).filter(Boolean);
    for (const seg of parts) {
      if (matchesToken(normToken(seg))) return true;
    }
    if (parts.length >= 2 && matchesToken(normToken(parts.slice(1).join("-")))) {
      return true;
    }
  }
  return false;
}

function hashDiscoveryStr(str) {
  let h = 2166136261 >>> 0;
  const s = String(str ?? "");
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619) >>> 0;
  return h >>> 0;
}

function pickRandomApp(list, currentId = "") {
  if (!Array.isArray(list) || !list.length) return null;
  if (list.length === 1) return list[0];
  const pool = currentId ? list.filter(item => item.id !== currentId) : list;
  const src = pool.length ? pool : list;
  return src[Math.floor(Math.random() * src.length)];
}

const UNSAFE_LAUNCH_CHARS_RE = /[\s\u0000-\u001f\u007f\\]/;
const USERINFO_AUTHORITY_RE = /^https?:\/\/[^/?#]*@/i;

function isSafeExternalLaunch(launch) {
  if (typeof launch !== "string" || !launch || launch.length > 2048) return false;
  if (UNSAFE_LAUNCH_CHARS_RE.test(launch)) return false;
  if (launch.startsWith("//") || USERINFO_AUTHORITY_RE.test(launch)) return false;
  if (!/^https:\/\//i.test(launch)) return false;
  try {
    const parsed = new URL(launch);
    return (
      parsed.protocol === "https:" &&
      Boolean(parsed.hostname) &&
      !parsed.username &&
      !parsed.password
    );
  } catch {
    return false;
  }
}

function isSafeSameOriginLaunch(raw) {
  if (typeof raw !== "string" || !raw || raw.length > 2048) return false;
  if (UNSAFE_LAUNCH_CHARS_RE.test(raw)) return false;
  if (!raw.startsWith("/") || raw.startsWith("//") || raw.includes("..")) return false;
  const rawPath = raw.split(/[?#]/, 1)[0];
  let decodedRaw = rawPath;
  for (let pass = 0; pass < 2; pass++) {
    let next;
    try {
      next = decodeURIComponent(decodedRaw);
    } catch {
      return false;
    }
    if (next.includes("..") || UNSAFE_LAUNCH_CHARS_RE.test(next) || next.includes("//")) {
      return false;
    }
    if (next === decodedRaw) break;
    decodedRaw = next;
  }
  let parsed;
  try {
    parsed = new URL(raw, "https://example.invalid");
  } catch {
    return false;
  }
  if (parsed.origin !== "https://example.invalid" || parsed.username || parsed.password) return false;
  let decoded;
  try {
    decoded = decodeURIComponent(parsed.pathname);
  } catch {
    return false;
  }
  if (decoded.includes("..") || UNSAFE_LAUNCH_CHARS_RE.test(decoded) || !SUPER_LAUNCH_RE.test(decoded)) {
    return false;
  }
  return SUPER_LAUNCH_RE.test(parsed.pathname) && SUPER_LAUNCH_RE.test(raw);
}

function isSuperHosted(x) {
  if (!x || typeof x !== "object" || x.hidden) return false;
  const id = typeof x.id === "string" ? x.id.trim() : "";
  if (!id || isNonAppItem(x) || id.toLowerCase() === "super") return false;
  if (
    [
      "tool", "utility", "tools", "finance", "home-everyday",
      "dev-electronics", "notes-productivity", "reference-tools",
      "viewers-media", "platforms", "cartridge-machines", "examples-fixtures",
    ].includes(x.category) ||
    x.playStyle === "tool"
  ) return false;
  if (id === "rally" || id === "lanterns") return true;
  const rawLaunch = typeof x.launch === "string" ? x.launch : "";
  if (rawLaunch) {
    if (UNSAFE_LAUNCH_CHARS_RE.test(rawLaunch)) return false;
    if (isSafeSameOriginLaunch(rawLaunch)) return true;
    const ns = typeof x.namespace === "string" ? x.namespace.trim() : "";
    if (ns && ns !== "id" && isSafeExternalLaunch(rawLaunch)) return true;
    return false;
  }
  const hasPlacement = Boolean(
    x.cabinetPlacement?.slot &&
    Number.isFinite(Number(x.cabinetPlacement.slot.x)) &&
    Number.isFinite(Number(x.cabinetPlacement.slot.y)),
  );
  if (hasPlacement) return true;
  const ns = typeof x.namespace === "string" ? x.namespace.trim() : "";
  const kindToken = normDiscoveryToken(x.kind);
  if (ns && ns !== "id") {
    return kindToken === "app" || kindToken === "cartridge" || Boolean(x.systemId) || Boolean(x.sha256);
  }
  return false;
}

function superDeepLink(x) {
  if (!isSuperHosted(x)) return "";
  const id = typeof x.id === "string" ? x.id.trim() : "";
  let url = "/try/super/?goto=" + encodeURIComponent(id);
  const slot = x.cabinetPlacement?.slot;
  if (slot && Number.isFinite(Number(slot.x)) && Number.isFinite(Number(slot.y))) {
    url += "&sx=" + encodeURIComponent(String(Number(slot.x))) + "&sy=" + encodeURIComponent(String(Number(slot.y)));
    if (slot.slotIndex != null && slot.slotIndex !== "" && Number.isInteger(Number(slot.slotIndex))) {
      url += "&slot=" + encodeURIComponent(String(Number(slot.slotIndex)));
    }
  }
  const worldPos = x.cabinetPlacement?.worldPos;
  if (worldPos && Number.isFinite(Number(worldPos.x)) && Number.isFinite(Number(worldPos.y))) {
    url += "&wx=" + encodeURIComponent(String(Number(worldPos.x))) + "&wy=" + encodeURIComponent(String(Number(worldPos.y)));
  }
  return url;
}

function isReplayCapable(x, extraReplay = false) {
  if (!x || typeof x !== "object" || x.hidden) return false;
  const id = typeof x.id === "string" ? x.id.trim().toLowerCase() : "";
  if (!id || REPLAY_EXCLUDED_IDS.has(id) || isPoolExcludedDiscoveryId(x.id)) return false;
  if (isNonAppItem(x)) return false;
  if (x.leaderboardSupport?.excluded === true) return false;
  const isCartridge =
    normDiscoveryToken(x.kind) === "cartridge" ||
    normDiscoveryToken(x.programKind) === "cartridge" ||
    (typeof x.systemId === "string" && x.systemId.trim() !== "");
  return Boolean(
    isCartridge ||
    x.hasReplayOverlay === true ||
    x.verified === true ||
    x.leaderboardSupport?.eligible === true ||
    extraReplay === true ||
    id === "rally"
  );
}

function replayOverlayURL(x, extraReplay = false) {
  if (!isReplayCapable(x, extraReplay)) return "";
  const id = typeof x.id === "string" ? x.id.trim() : "";
  return "/try/player/replays/?app=" + encodeURIComponent(id) + "&overlay=1";
}

function utcDateKey(date = new Date()) {
  const d = date instanceof Date ? date : new Date(date);
  return Number.isNaN(d.getTime()) ? new Date().toISOString().slice(0, 10) : d.toISOString().slice(0, 10);
}

function dailyFeaturedChallenge(listings, utcDateStr) {
  if (!Array.isArray(listings) || !listings.length) return null;
  const visibleItems = listings.filter(x =>
    x && typeof x === "object" && !x.hidden &&
    typeof x.id === "string" && x.id.trim() && x.id.trim().toLowerCase() !== "super" &&
    !isNonAppItem(x)
  );
  if (!visibleItems.length) return null;
  const day = typeof utcDateStr === "string" && /^\d{4}-\d{2}-\d{2}$/.test(utcDateStr.trim())
    ? utcDateStr.trim()
    : utcDateKey();
  const preferred = visibleItems.filter(x =>
    x.namespace === "id" && !isNonAppItem(x) && x.id.trim().toLowerCase() !== "super" &&
    (
      isReplayCapable(x) ||
      x.featured ||
      ["game", "arcade-action", "puzzle-logic", "tabletop-cards", "strategy-roguelikes"].includes(x.category) ||
      (Array.isArray(x.genres) && x.genres.length > 0)
    )
  );
  const fallbackId = visibleItems.filter(x => x.namespace === "id" && !isNonAppItem(x) && x.id.trim().toLowerCase() !== "super");
  const pool = (preferred.length ? preferred : fallbackId.length ? fallbackId : visibleItems)
    .slice()
    .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  const h = hashDiscoveryStr("id-daily-challenge:" + day);
  const item = pool[h % pool.length];
  return {
    date: day,
    seed: (h % 999983) + 1,
    id: item.id,
    title: item.title || item.id,
    item,
    label: "Daily challenge · " + day,
  };
}

function becauseYouPlayed(listings, recentIds, limit = 6) {
  if (!Array.isArray(listings) || !listings.length || !Array.isArray(recentIds) || !recentIds.length) return [];
  const playedIds = new Set(recentIds.filter(id => typeof id === "string" && id.trim()).map(id => id.trim()));
  if (!playedIds.size) return [];
  const max = Number.isFinite(limit) && limit > 0 ? Math.min(24, Math.floor(limit)) : 6;
  const byId = new Map(
    listings
      .filter(x => x && typeof x === "object" && typeof x.id === "string" && x.id.trim())
      .map(x => [x.id.trim(), x])
  );
  const playedItems = [...playedIds].map(id => byId.get(id)).filter(x => x && !x.hidden);
  if (!playedItems.length) return [];
  const weights = new Map();
  const bump = (token, w) => {
    const key = typeof token === "string" ? token.trim().toLowerCase() : "";
    if (!key) return;
    weights.set(key, (weights.get(key) || 0) + w);
  };
  for (const item of playedItems) {
    for (const g of asArray(item.genres)) if (typeof g === "string") bump("g:" + g, 3);
    for (const m of asArray(item.mechanics)) if (typeof m === "string") bump("m:" + m, 2);
    for (const t of asArray(item.tags)) if (typeof t === "string") bump("t:" + t, 1);
    if (typeof item.playStyle === "string" && item.playStyle && item.playStyle !== "tool") bump("p:" + item.playStyle, 2);
    if (typeof item.category === "string" && item.category) bump("c:" + item.category, 1);
  }
  if (!weights.size) return [];
  const scored = [];
  for (const cand of listings) {
    const candId = typeof cand?.id === "string" ? cand.id.trim() : "";
    if (!cand || !candId || cand.hidden || playedIds.has(candId) || isNonAppItem(cand)) continue;
    let score = 0;
    const seen = new Set();
    const check = token => {
      const key = typeof token === "string" ? token.trim().toLowerCase() : "";
      if (!key || seen.has(key)) return;
      seen.add(key);
      score += weights.get(key) || 0;
    };
    for (const g of asArray(cand.genres)) if (typeof g === "string") check("g:" + g);
    for (const m of asArray(cand.mechanics)) if (typeof m === "string") check("m:" + m);
    for (const t of asArray(cand.tags)) if (typeof t === "string") check("t:" + t);
    if (typeof cand.playStyle === "string" && cand.playStyle && cand.playStyle !== "tool") check("p:" + cand.playStyle);
    if (typeof cand.category === "string" && cand.category) check("c:" + cand.category);
    if (score > 0) scored.push({ item: cand, id: candId, score, q: safeNum(cand.qualityScore) });
  }
  scored.sort((a, b) => b.score - a.score || b.q - a.q || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  return scored.slice(0, max).map(entry => entry.item);
}

const MOOD_CHIPS = Object.freeze([
  Object.freeze({ id: "quick", label: "Quick (<5m)" }),
  Object.freeze({ id: "puzzle", label: "Puzzle" }),
  Object.freeze({ id: "arcade", label: "Arcade" }),
  Object.freeze({ id: "cozy", label: "Cozy" }),
]);

const MOOD_TOKEN_RE = {
  quick: /\b(?:quick|short|micro|bite-?size|instant|casual|arcade|rush|sprint|blitz|daily|dice|word|trivia|reflex|reaction|memory|seconds|minute|5m)\b/i,
  puzzle: /\b(?:puzzle|logic|sokoban|sudoku|nonogram|picross|crossword|kakuro|slitherlink|masyu|shikaku|fillomino|binairo|futoshiki|tents|queens|maze|match|tile|sliding|pipe|path|brain|riddle|cipher|word|memory|fifteen|peg|bridges|minesweeper|grid)\b/i,
  arcade: /\b(?:arcade|shooter|action|platformer|racing|kart|drift|pinball|bricks|breakout|invaders|asteroids|runner|dodge|reflex|score-?attack|roguelike|twinstick|brawler|tank|rally|pong|paddle|snake)\b/i,
  cozy: /\b(?:cozy|relax|calm|chill|zen|garden|farm|sand|fish|plant|flower|pet|craft|paint|draw|music|lounge|solitaire|patience|freecell|spider|mahjong|ambient|peaceful|gentle|slow|sandbox|builder|town|haven|cloud|lantern|sky|tea|bakery|orchard|honey|tide)\b/i,
};

function matchesMood(x, moodId) {
  if (!moodId) return true;
  const re = typeof moodId === "string" && Object.hasOwn(MOOD_TOKEN_RE, moodId) ? MOOD_TOKEN_RE[moodId] : null;
  if (!re) return true;
  if (!x || typeof x !== "object") return false;
  if (moodId === "quick" && x.quickPlay === true) return true;
  const text = [
    x.id, x.title, x.description, x.category, x.playStyle,
    ...asArray(x.genres), ...asArray(x.tags), ...asArray(x.mechanics),
  ].filter(v => typeof v === "string").join(" ");
  return re.test(text);
}
const VERIFIED_CENSUS_STATES = new Set(["verified", "audited", "pass"]);

function isVerifiedListing(x) {
  if (!x || typeof x !== "object" || x.hidden) return false;
  const id = typeof x.id === "string" ? x.id.trim().toLowerCase() : "";
  if (!id || REPLAY_EXCLUDED_IDS.has(id)) return false;
  if (x.verified === false || x.census?.verified === false) return false;
  if (typeof x.censusStatus === "string") {
    const st = x.censusStatus.trim().toLowerCase();
    if (st && !VERIFIED_CENSUS_STATES.has(st)) return false;
    if (VERIFIED_CENSUS_STATES.has(st)) return true;
  }
  if (typeof x.census?.status === "string") {
    const st = x.census.status.trim().toLowerCase();
    if (st && !VERIFIED_CENSUS_STATES.has(st)) return false;
    if (VERIFIED_CENSUS_STATES.has(st)) return true;
  }
  if (x.census?.verified === true || x.verified === true) return true;
  return false;
}
// Explicit picks also cover hosted games, which have no Roc quality metadata.
// Only recommend releases that can actually launch in this catalog.
const RACE_TITLES = ["summit-circuit","windward","powder-gates","skyline-roll","driftline",
  "comet-rally","dockyard-dash","lantern-karts","slipstream-sleds","gravity-slalom","aurora-reach","river-crossing"];
const EDITOR_PICKS = ["super","windward","summit-circuit","driftline","asteroids","cloud-cobbler",
  "sky-courier","pacifism","flight","powder-gates","skyline-roll","dockyard-dash","chess","checkers",
  "comet-rally","space-invaders","aurora-reach","sprite-studio","irc","forums","vault"];
function recommendable(x) {
  if (!x || typeof x !== "object" || x.hidden) return false;
  const id = typeof x.id === "string" ? x.id.trim().toLowerCase() : "";
  if (!id || ["orbit","cells","colony","burrow"].includes(id)) return false;
  const nonApp = new Set(["platform","cartridge-machine","fixture-subset","fixture","id-roc-platform","roc-app-platform"]);
  const norm = v => (typeof v === "string" ? v.trim().toLowerCase().replace(/[\s_]+/g, "-") : "");
  return x.namespace === "id" &&
    !nonApp.has(norm(x.kind)) && !nonApp.has(norm(x.runtimeKind)) &&
    !nonApp.has(norm(x.programKind)) && !nonApp.has(norm(x.leaderboardSupport?.reason)) &&
    x.playable !== false &&
    x.degraded !== true && typeof x.launch === "string" && x.launch.startsWith("/try/");
}
function racing(x) {
  if (!recommendable(x)) return false;
  const id = x.id.trim().toLowerCase();
  const genres = Array.isArray(x.genres) ? x.genres : [];
  const tags = Array.isArray(x.tags) ? x.tags : [];
  return RACE_TITLES.includes(id) ||
    (["game", "arcade-action", "puzzle-logic", "tabletop-cards", "strategy-roguelikes"].includes(x.category) &&
      [x.primaryGenre, ...genres, ...tags].some(g => g === "racing" || g === "sailing"));
}
function featuredListing(x) {
  if (!x || typeof x !== "object" || x.hidden || isNonAppItem(x)) return false;
  return x.featured === true || (recommendable(x) &&
    (x.qualityTier === "featured" || EDITOR_PICKS.includes(x.id.trim().toLowerCase())));
}
function recommendations(listings, recentIds, limit=6) {
  const safeListings = Array.isArray(listings) ? listings : [];
  const available = safeListings.filter(recommendable);
  const cleanRecent = Array.isArray(recentIds)
    ? recentIds.filter(id => typeof id === "string" && id.trim()).map(id => id.trim())
    : [];
  const played = new Set(cleanRecent);
  const source = cleanRecent.map(id => available.find(x => x.id.trim() === id)).find(Boolean);
  const picks = new Map();
  function add(item) {
    const id = typeof item?.id === "string" ? item.id.trim() : "";
    if (item && id && !played.has(id) && picks.size < limit) picks.set(id, item);
  }
  if (source && racing(source)) {
    for (const id of RACE_TITLES) add(available.find(x => x.id.trim() === id));
  }
  if (source) {
    const gameCats = ["game", "arcade-action", "puzzle-logic", "tabletop-cards", "strategy-roguelikes"];
    const similar = gameCats.includes(source.category) || racing(source)
      ? available.filter(x => gameCats.includes(x.category) || racing(x)) : available;
    for (const item of becauseYouPlayed(similar, cleanRecent, limit)) add(item);
  }
  for (const id of EDITOR_PICKS) add(available.find(x => x.id.trim() === id));
  for (const item of available.filter(featuredListing)) add(item);
  return {source,items:[...picks.values()]};
}
function listingOrder(mode, suggested=[]) {
  const order = new Map([...new Set([...suggested.map(x=>x.id),...EDITOR_PICKS])].map((id,i)=>[id,i]));
  const rank = x=>x.namespace==="id" && order.has(x.id) ? order.get(x.id) : 100;
  const metric = ["active","users","downloads"].includes(mode) ? mode : "";
  return (a,b)=>{
    const alpha = String(a?.title ?? "").localeCompare(String(b?.title ?? "")) || String(a?.id ?? "").localeCompare(String(b?.id ?? ""));
    if (mode==="title") return alpha;
    if (metric) return safeNum(b[metric])-safeNum(a[metric]) || alpha;
    return rank(a)-rank(b) || Number(featuredListing(b))-Number(featuredListing(a)) ||
      safeNum(b.qualityScore)-safeNum(a.qualityScore) || safeNum(b.users)-safeNum(a.users) || alpha;
  };
}
// END_DISCOVERY_HELPERS

export {
  MOOD_CHIPS,
  becauseYouPlayed,
  dailyFeaturedChallenge,
  isReplayCapable,
  isSuperHosted,
  isVerifiedListing,
  matchesMood,
  pickRandomApp,
  replayOverlayURL,
  superDeepLink,
  utcDateKey,
};

// BEGIN_FILTER_A11Y_HELPERS
const FILTER_NAV_KEYS = new Set([
  "ArrowLeft",
  "ArrowRight",
  "ArrowUp",
  "ArrowDown",
  "Home",
  "End",
]);

function isFilterButtonEnabled(btn) {
  if (!btn || typeof btn !== "object") return false;
  if (btn.disabled || btn.hidden) return false;
  if (typeof btn.hasAttribute === "function") {
    if (btn.hasAttribute("disabled") || btn.hasAttribute("hidden")) return false;
  }
  if (typeof btn.getAttribute === "function") {
    if (btn.getAttribute("aria-hidden") === "true") return false;
    if (btn.getAttribute("aria-disabled") === "true") return false;
  }
  return true;
}

function nextFilterIndex(buttons, currentIndex, key, { rtl = false } = {}) {
  if (!Array.isArray(buttons) || !buttons.length || !FILTER_NAV_KEYS.has(key)) return -1;
  const enabled = [];
  for (let i = 0; i < buttons.length; i++) {
    if (isFilterButtonEnabled(buttons[i])) enabled.push(i);
  }
  if (!enabled.length) return -1;
  if (key === "Home") return enabled[0];
  if (key === "End") return enabled[enabled.length - 1];
  const step =
    key === "ArrowRight" ? (rtl ? -1 : 1) :
    key === "ArrowLeft" ? (rtl ? 1 : -1) :
    key === "ArrowDown" ? 1 : -1;
  const pos = enabled.indexOf(currentIndex);
  if (pos === -1) return step > 0 ? enabled[0] : enabled[enabled.length - 1];
  return enabled[(pos + step + enabled.length) % enabled.length];
}

function ensureFilterButtonType(btn) {
  if (!btn || typeof btn !== "object") return;
  const hasTypeAttr = typeof btn.getAttribute === "function" ? btn.getAttribute("type") === "button" : btn.type === "button";
  if (!hasTypeAttr && typeof btn.setAttribute === "function") btn.setAttribute("type", "button");
  if (btn.type !== "button") {
    try { btn.type = "button"; } catch { /* read-only in minimal double */ }
  }
}

function syncPressedStates(buttons, isPressed) {
  if (!buttons) return;
  for (const btn of buttons) {
    if (!btn) continue;
    ensureFilterButtonType(btn);
    if (typeof btn.setAttribute === "function") {
      btn.setAttribute("aria-pressed", String(Boolean(isPressed(btn))));
    }
  }
}

const filterNavContainers = new WeakSet();

function installFilterArrowNav(container, selector = "button", { onMove, getDirection } = {}) {
  if (!container || typeof container.addEventListener !== "function") return null;
  if (filterNavContainers.has(container)) return null;
  const handler = event => {
    if (!event || event.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    if (!FILTER_NAV_KEYS.has(event.key)) return;
    const buttons = Array.from(container.querySelectorAll(selector));
    if (!buttons.length) return;
    const target = event.target && typeof event.target.closest === "function"
      ? event.target.closest(selector)
      : event.target;
    const currentIndex = buttons.indexOf(target);
    if (currentIndex === -1) return;
    const rtl = typeof getDirection === "function"
      ? getDirection(target) === "rtl"
      : typeof globalThis.getComputedStyle === "function"
        ? globalThis.getComputedStyle(target)?.direction === "rtl"
        : false;
    const next = nextFilterIndex(buttons, currentIndex, event.key, { rtl });
    if (next === -1) return;
    event.preventDefault?.();
    buttons[next]?.focus?.();
    if (typeof onMove === "function") onMove(buttons[next], next);
  };
  container.addEventListener("keydown", handler);
  filterNavContainers.add(container);
  return () => {
    container.removeEventListener?.("keydown", handler);
    filterNavContainers.delete(container);
  };
}
// END_FILTER_A11Y_HELPERS

export {
  FILTER_NAV_KEYS,
  ensureFilterButtonType,
  installFilterArrowNav,
  isFilterButtonEnabled,
  nextFilterIndex,
  syncPressedStates,
};
// BEGIN_GENRE_FILTER_HELPERS
const GENRE_FILTER_SLUG_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const GENRE_FILTER_PROTO_KEYS = new Set([
  "__proto__",
  "constructor",
  "prototype",
  "tostring",
  "valueof",
  "hasownproperty",
]);
const GENRE_DISPLAY_OVERRIDES = Object.freeze({
  "bbs-door": "BBS door",
  "beat-em-up": "Beat 'em up",
  "dev-tool": "Dev tool",
  "mmorpg": "MMORPG",
  "rpg": "RPG",
});

function isValidGenreFilterSlug(slug) {
  return (
    typeof slug === "string" &&
    slug.length >= 1 &&
    slug.length <= 32 &&
    GENRE_FILTER_SLUG_RE.test(slug) &&
    !GENRE_FILTER_PROTO_KEYS.has(slug)
  );
}

function parseGenreParam(search) {
  if (typeof search !== "string" || !search) return "";
  let params;
  try {
    params = new URLSearchParams(search.startsWith("?") ? search : "?" + search);
  } catch {
    return "";
  }
  const raw = params.get("genre");
  if (typeof raw !== "string") return "";
  const slug = raw.trim().toLowerCase();
  return isValidGenreFilterSlug(slug) ? slug : "";
}

function collectGenreCounts(items) {
  if (!Array.isArray(items)) return [];
  const counts = new Map();
  for (const item of items) {
    if (!item || typeof item !== "object" || item.hidden) continue;
    const seen = new Set();
    const candidates = [];
    if (typeof item.primaryGenre === "string") candidates.push(item.primaryGenre);
    if (Array.isArray(item.genres)) candidates.push(...item.genres);
    for (const raw of candidates) {
      if (typeof raw !== "string") continue;
      const slug = raw.trim();
      if (!isValidGenreFilterSlug(slug) || seen.has(slug)) continue;
      seen.add(slug);
      counts.set(slug, (counts.get(slug) || 0) + 1);
    }
  }
  return [...counts.entries()]
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([slug, count]) => ({ slug, count }));
}

function matchesGenreFilter(item, genreSlug) {
  if (genreSlug === "" || genreSlug === null || genreSlug === undefined) return true;
  if (typeof genreSlug !== "string" || !isValidGenreFilterSlug(genreSlug)) return false;
  if (!item || typeof item !== "object") return false;
  if (item.primaryGenre === genreSlug) return true;
  return Array.isArray(item.genres) && item.genres.includes(genreSlug);
}

function genreDisplayLabel(slug) {
  if (typeof slug !== "string") return "";
  const clean = slug.trim().toLowerCase();
  if (!isValidGenreFilterSlug(clean)) return "";
  if (Object.hasOwn(GENRE_DISPLAY_OVERRIDES, clean)) return GENRE_DISPLAY_OVERRIDES[clean];
  return clean.charAt(0).toUpperCase() + clean.slice(1).replaceAll("-", " ");
}
// END_GENRE_FILTER_HELPERS

export {
  CATEGORY_TREE,
  LEGACY_CATEGORY_SLUG_ALIASES,
  categoryNode,
  collectGenreCounts,
  genreDisplayLabel,
  matchesGenreFilter,
  parseGenreParam,
  resolveDirectoryCategorySlug,
};

// BEGIN_TAXONOMY_FILTER_HELPERS
const TAXONOMY_SLUG_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const TAXONOMY_PROTO_KEYS = new Set([
  "__proto__",
  "constructor",
  "prototype",
  "tostring",
  "valueof",
  "hasownproperty",
]);
const TAXONOMY_DISPLAY_OVERRIDES = Object.freeze({
  "ab-compare": "A/B compare",
  "bbs-door": "BBS door",
  "beat-em-up": "Beat 'em up",
  "cidr": "CIDR",
  "dev": "Developer",
  "dev-tool": "Dev tool",
  "home-diy": "Home & DIY",
  "id-graph": "ID Graph",
  "ipv4": "IPv4",
  "ipv6": "IPv6",
  "mmo": "MMO",
  "mmorpg": "MMORPG",
  "pvp": "PvP",
  "rpg": "RPG",
  "sha256-wall-commit": "SHA-256 wall commit",
  "xp-gems": "XP gems",
});

function isValidTaxonomySlug(slug) {
  return (
    typeof slug === "string" &&
    slug.length >= 1 &&
    slug.length <= 32 &&
    TAXONOMY_SLUG_RE.test(slug) &&
    !TAXONOMY_PROTO_KEYS.has(slug)
  );
}

function parseTaxonomyParam(search, paramName) {
  if (typeof search !== "string" || !search) return "";
  let params;
  try {
    params = new URLSearchParams(search.startsWith("?") ? search : "?" + search);
  } catch {
    return "";
  }
  const raw = params.get(paramName);
  if (typeof raw !== "string") return "";
  const slug = raw.trim().toLowerCase();
  return isValidTaxonomySlug(slug) ? slug : "";
}

function parseTopicParam(search) {
  return parseTaxonomyParam(search, "topic");
}

function parseTagParam(search) {
  return parseTaxonomyParam(search, "tag");
}

function parseMechanicParam(search) {
  return parseTaxonomyParam(search, "mechanic");
}

function collectListFacetCounts(items, field) {
  if (!Array.isArray(items)) return [];
  const counts = new Map();
  for (const item of items) {
    if (!item || typeof item !== "object" || item.hidden) continue;
    const rawList = item[field];
    if (!Array.isArray(rawList)) continue;
    const seen = new Set();
    for (const raw of rawList) {
      if (typeof raw !== "string") continue;
      const slug = raw.trim();
      if (!isValidTaxonomySlug(slug) || seen.has(slug)) continue;
      seen.add(slug);
      counts.set(slug, (counts.get(slug) || 0) + 1);
    }
  }
  return [...counts.entries()]
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([slug, count]) => ({ slug, count }));
}

function collectTopicCounts(items) {
  return collectListFacetCounts(items, "topics");
}

function collectTagCounts(items) {
  return collectListFacetCounts(items, "tags");
}

function collectMechanicCounts(items) {
  return collectListFacetCounts(items, "mechanics");
}

function matchesListFacetFilter(item, field, slug) {
  if (slug === "" || slug === null || slug === undefined) return true;
  if (typeof slug !== "string" || !isValidTaxonomySlug(slug)) return false;
  if (!item || typeof item !== "object") return false;
  const list = item[field];
  return Array.isArray(list) && list.includes(slug);
}

function matchesTopicFilter(item, topicSlug) {
  return matchesListFacetFilter(item, "topics", topicSlug);
}

function matchesTagFilter(item, tagSlug) {
  return matchesListFacetFilter(item, "tags", tagSlug);
}

function matchesMechanicFilter(item, mechanicSlug) {
  return matchesListFacetFilter(item, "mechanics", mechanicSlug);
}

function taxonomyDisplayLabel(slug) {
  if (typeof slug !== "string") return "";
  const clean = slug.trim().toLowerCase();
  if (!isValidTaxonomySlug(clean)) return "";
  if (Object.hasOwn(TAXONOMY_DISPLAY_OVERRIDES, clean)) return TAXONOMY_DISPLAY_OVERRIDES[clean];
  return clean.charAt(0).toUpperCase() + clean.slice(1).replaceAll("-", " ");
}
// END_TAXONOMY_FILTER_HELPERS

export {
  collectMechanicCounts,
  collectTagCounts,
  collectTopicCounts,
  isValidTaxonomySlug,
  matchesMechanicFilter,
  matchesTagFilter,
  matchesTopicFilter,
  parseMechanicParam,
  parseTagParam,
  parseTopicParam,
  taxonomyDisplayLabel,
};

function syncTaxonomyUrl() {
  const url = new URL(location.href);
  const cleanGenre = parseGenreParam("?genre=" + encodeURIComponent(activeGenre ?? ""));
  const cleanTopic = parseTopicParam("?topic=" + encodeURIComponent(activeTopic ?? ""));
  const cleanTag = parseTagParam("?tag=" + encodeURIComponent(activeTag ?? ""));
  const cleanMechanic = parseMechanicParam("?mechanic=" + encodeURIComponent(activeMechanic ?? ""));
  if (cleanGenre) url.searchParams.set("genre", cleanGenre);
  else url.searchParams.delete("genre");
  if (cleanTopic) url.searchParams.set("topic", cleanTopic);
  else url.searchParams.delete("topic");
  if (cleanTag) url.searchParams.set("tag", cleanTag);
  else url.searchParams.delete("tag");
  if (cleanMechanic) url.searchParams.set("mechanic", cleanMechanic);
  else url.searchParams.delete("mechanic");
  if (url.href !== location.href) history.replaceState(null, "", url);
}

function syncGenreUrl(slug) {
  activeGenre = parseGenreParam("?genre=" + encodeURIComponent(slug ?? ""));
  syncTaxonomyUrl();
}

function populateFacetSelect(select, allLabel, counts, selectedSlug, labelFn) {
  if (!select) return;
  const options = counts.map(({ slug, count }) => new Option(`${labelFn(slug)} (${count})`, slug));
  if (selectedSlug && !counts.some(entry => entry.slug === selectedSlug)) {
    options.push(new Option(`${labelFn(selectedSlug)} (0)`, selectedSlug));
    options.sort((a, b) => (a.value < b.value ? -1 : a.value > b.value ? 1 : 0));
  }
  select.replaceChildren(new Option(allLabel, ""), ...options);
  select.value = selectedSlug;
}

function populateDirectoryGenres(selectedGenre = activeGenre) {
  const genreSelect = $("#directory-genre");
  if (!genreSelect) return;
  const cleanSelected = parseGenreParam("?genre=" + encodeURIComponent(selectedGenre || ""));
  const counts = collectGenreCounts(entries());
  populateFacetSelect(genreSelect, "All genres", counts, cleanSelected, genreDisplayLabel);
}

function populateDirectoryTopics(selectedTopic = activeTopic) {
  const topicSelect = $("#directory-topic");
  const cleanSelected = parseTopicParam("?topic=" + encodeURIComponent(selectedTopic || ""));
  const counts = collectTopicCounts(entries());
  populateFacetSelect(topicSelect, "All topics", counts, cleanSelected, taxonomyDisplayLabel);
  populateFacetSelect($("#list-topic"), "All topics", counts, cleanSelected, taxonomyDisplayLabel);
}

function populateDirectoryTags(selectedTag = activeTag) {
  const tagSelect = $("#directory-tag");
  const cleanSelected = parseTagParam("?tag=" + encodeURIComponent(selectedTag || ""));
  const counts = collectTagCounts(entries());
  populateFacetSelect(tagSelect, "All tags", counts, cleanSelected, taxonomyDisplayLabel);
  populateFacetSelect($("#list-tag"), "All tags", counts, cleanSelected, taxonomyDisplayLabel);
}

function filterByGenre(slug) {
  const clean = parseGenreParam("?genre=" + encodeURIComponent(slug ?? ""));
  activeGenre = activeGenre === clean ? "" : clean;
  syncGenreUrl(activeGenre);
  browse();
  if (activeGenre) openDirectory("", "", undefined, "", activeGenre);
}

function filterByTopic(slug) {
  const clean = parseTopicParam("?topic=" + encodeURIComponent(slug ?? ""));
  activeTopic = activeTopic === clean ? "" : clean;
  syncTaxonomyUrl();
  browse();
  if (activeTopic) openDirectory("", "", undefined, "", undefined, activeTopic);
}

function filterByTag(slug) {
  const clean = parseTagParam("?tag=" + encodeURIComponent(slug ?? ""));
  activeTag = activeTag === clean ? "" : clean;
  syncTaxonomyUrl();
  browse();
  if (activeTag) openDirectory("", "", undefined, "", undefined, undefined, activeTag);
}

function filterByMechanic(slug) {
  const clean = parseMechanicParam("?mechanic=" + encodeURIComponent(slug ?? ""));
  activeMechanic = activeMechanic === clean ? "" : clean;
  syncTaxonomyUrl();
  browse();
  if (activeMechanic) openDirectory("", "", undefined, "", undefined, undefined, undefined, activeMechanic);
}

function appendCardBadges(container, x, { includeVerified = false } = {}) {
  const badges = [];
  if (includeVerified && isVerifiedListing(x)) {
    const badge = el("span", "✓ Verified", "verified-badge");
    badge.title = "Verified in Store census";
    badges.push(badge);
  }
  if (x.qualityTier === "featured") {
    const tier = el("span", "Featured", "card-badge warm");
    tier.title = "Featured quality tier";
    badges.push(tier);
  } else if (x.qualityTier === "arcade") {
    const tier = el("span", "Arcade", "card-badge");
    tier.title = "Arcade quality tier";
    badges.push(tier);
  }
  if (x.hasProgression === true) {
    const prog = el("span", "Progression", "card-badge");
    prog.title = "Has levels or progression";
    badges.push(prog);
  }
  if (x.hasReplayOverlay === true) {
    const replay = el("span", "Replay", "card-badge accent");
    replay.title = "Supports replay overlay";
    badges.push(replay);
  }
  if (!badges.length) return false;
  const wrap = el("span", null, "card-badges");
  wrap.append(...badges);
  container.append(wrap);
  return true;
}

function filteredDirectoryRows() {
  const query = $("#directory-search").value.trim();
  const group = $("#directory-category").value;
  const genre = $("#directory-genre") ? $("#directory-genre").value : activeGenre;
  const topic = $("#directory-topic") ? $("#directory-topic").value : activeTopic;
  const tag = $("#directory-tag") ? $("#directory-tag").value : activeTag;
  const mode = $("#directory-mode").value;
  const accepts = modeFilters.find(([,value])=>value===mode)?.[2];
  const filtered = entries().filter(x=>(!accepts || accepts(x)) &&
    (group === "copies" ? hasCopy(x) : group==="Touch games" ? touchGame(x) : group==="Racing & sailing" ? racing(x) : group==="Games" ? isGame(x) : group==="Tools" ? categoryGroup(x) === "Tools" : !group || category(x) === group) &&
    matchesGenreFilter(x, genre) &&
    matchesTopicFilter(x, topic) &&
    matchesTagFilter(x, tag) &&
    matchesMechanicFilter(x, activeMechanic));
  return rankCatalogQuery(
    filtered,
    query,
    "directory",
    listingOrder($("#catalog-sort")?.value, discoveryPicks().items),
  );
}
function renderDirectoryActiveFilters() {
  let bar = $("#directory-active-filters");
  if (!bar) {
    const anchor = $("#directory .directory-filters");
    if (!anchor) return;
    bar = el("div", null, "active-filter-pills directory-active-filters");
    bar.id = "directory-active-filters";
    bar.setAttribute("aria-label", "Active directory filters");
    bar.hidden = true;
    anchor.after(bar);
  }
  const cleanMechanic = parseMechanicParam("?mechanic=" + encodeURIComponent(activeMechanic || ""));
  if (!cleanMechanic) {
    bar.hidden = true;
    bar.replaceChildren();
    return;
  }
  const label = taxonomyDisplayLabel(cleanMechanic);
  const pill = button(`Mechanic: ${label} ×`, () => {
    activeMechanic = "";
    syncTaxonomyUrl();
    renderDirectory();
    browse();
    directoryAddress();
  }, "directory-clear-mechanic", "active-filter-pill");
  pill.dataset.mechanic = cleanMechanic;
  pill.setAttribute("aria-label", `Clear mechanic filter: ${label}`);
  bar.hidden = false;
  bar.replaceChildren(pill);
}
// The directory has its own filters. A mood, publisher or search on the
// underlying page must never redirect a choice to a different release.
function selectDirectoryListing(id, mode = "") {
  directory.close();
  publisher = activeMood = "";
  tab = "all";
  const chosen = entries().find(e => e.id === id);
  if (chosen) clearIncompatibleAppFilters(chosen);
  $("#search").value = "";
  $("#platform").value = mode;
  browse(id);
}
function focusListing() {
  const title = $("#title");
  if (title) {
    title.tabIndex = -1;
    title.focus({preventScroll:true});
  }
  $("#detail").scrollIntoView({block:"start"});
}
function renderDirectory() {
  const query = $("#directory-search").value.trim().toLowerCase();
  const group = $("#directory-category").value;
  const genre = $("#directory-genre") ? $("#directory-genre").value : activeGenre;
  const topic = $("#directory-topic") ? $("#directory-topic").value : activeTopic;
  const tag = $("#directory-tag") ? $("#directory-tag").value : activeTag;
  const isGamesGroup = group === "Games" || CATEGORY_TREE.some(n => n.isGameGroup && n.label === group);
  $("#game-gallery").hidden=!isGamesGroup;
  $("#game-gallery").href=withTarget("/try/player/?app=midway");
  const mode = $("#directory-mode").value;
  renderDirectoryActiveFilters();
  $("#directory-reset").disabled = !group && !genre && !topic && !tag && !activeMechanic && !query && !mode;
  const rows = filteredDirectoryRows();
  if ($("#directory-random")) $("#directory-random").disabled = rows.length === 0;
  const list = $("#directory-list");
  $("#directory-count").textContent = rows.length === 1 ? "1 result" : rows.length+" results";
  list.replaceChildren(...rows.map(x=>{
    // Only bundled, single-shard releases can start directly. All others
    // retain the regular details, shard chooser and external-site warning.
    const direct = x.namespace === "id" && x.shards === 1 && !!safeLocalLaunch(x.launch);
    const item = el("li");
    const row = button("",async ()=>{
      const previous = direct && {
        tab, publisher, id:app.snapshot(), search:$("#search").value, platform:$("#platform").value,
        genre:activeGenre, mood:activeMood, sheetScroll:directory.scrollTop, topic:activeTopic, tag:activeTag, mechanic:activeMechanic, scroll:list.scrollTop, selected:x.id
      };
      selectDirectoryListing(x.id);
      if (!direct) return focusListing();
      directoryState = previous;
      try { await launch(x,1); }
      finally {
        // A redirected conversation or failed launch has no player close event.
        if (!playerActive && directoryState === previous) directoryState = undefined;
      }
    });
    row.dataset.id = x.id;
    const label = el("span");
    const safeGenres = asArray(x.genres).filter(g => typeof g === "string" && g);
    const genreList = safeGenres.length ? safeGenres : (typeof x.primaryGenre === "string" && x.primaryGenre ? [x.primaryGenre] : []);
    const genreHint = genreList.length ? " · "+genreList.slice(0,2).join(", ") : "";
    const info = el("small",category(x)+genreHint+" · ");
    info.append(hasCopy(x) ? "Saved here" : publisherName(x.namespace));
    label.append(el("strong",String(x.title ?? "")));
    appendCardBadges(label, x);
    label.append(info);
    row.append(artwork(x,true),label,el("span",direct ? openLabel(x) : "Details","directory-action"));
    item.append(row);
    if (direct && ((isGame(x) && isGamesGroup) || mode)) {
      const info = el("a","Preview","directory-preview");
      info.setAttribute("aria-label","Preview "+String(x.title ?? ""));
      info.href = roomLink("?id="+encodeURIComponent(x.id)+(community ? "&community=1" : ""),x.id);
      info.onclick = event=>{
        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        selectDirectoryListing(x.id, mode);
        focusListing();
      };
      item.classList.add("game-entry");
      item.append(info);
    }
    return item;
  }));
  if (!rows.length) list.append(el("li","No matches. Try another category or a shorter search.","empty"));
  revealCovers();
  list.scrollTop = 0;
  clearTimeout(addressTimer);
  addressTimer = setTimeout(directoryAddress,180);
}
function openDirectory(slug = "", query = "", state, mode = "", genre = undefined, topic = undefined, tag = undefined, mechanic = undefined) {
  if (state) slug = categorySlug($("#directory-category").value);
  const search = $("#directory-search");
  if (!state) search.value = query.slice(0,search.maxLength);
  const select = $("#directory-mode");
  const before = state ? select.value : mode;
  select.replaceChildren(new Option("All modes",""),...modeFilters
    .filter(([, ,test])=>data.listings.some(test)).map(([label,value])=>new Option(label,value)));
  if ([...select.options].some(option=>option.value===before)) select.value = before;
  const populated = new Set(entries().map(category));
  const options = CATEGORY_TREE.map(n => n.label).filter(label => populated.has(label));
  if (!options.includes("Tools") && entries().some(x => categoryGroup(x) === "Tools")) {
    const firstToolIdx = options.findIndex(label => CATEGORY_TREE.some(n => n.label === label && n.group === "Tools"));
    if (firstToolIdx >= 0) options.splice(firstToolIdx, 0, "Tools");
    else options.push("Tools");
  }
  if (entries().some(isGame)) options.unshift("Games");
  if (entries().some(touchGame)) options.unshift("Touch games");
  if (entries().some(racing)) options.push("Racing & sailing");
  scanCopies();
  const count = entries().filter(hasCopy).length;
  $("#directory-category").replaceChildren(new Option("All categories",""),
    ...(count ? [new Option("Saved in this browser ("+count+")","copies")] : []),
    ...options.map(x=>new Option(x,x)));
  $("#directory-category").value = state && count && slug === "copies" ? "copies" : resolveDirectoryCategorySlug(slug, options);
  activeGenre = state
    ? parseGenreParam("?genre=" + encodeURIComponent(state.genre ?? activeGenre ?? ""))
    : (genre !== undefined ? parseGenreParam("?genre=" + encodeURIComponent(genre || "")) : activeGenre);
  activeTopic = state
    ? parseTopicParam("?topic=" + encodeURIComponent(state.topic ?? activeTopic ?? ""))
    : (topic !== undefined ? parseTopicParam("?topic=" + encodeURIComponent(topic || "")) : activeTopic);
  activeTag = state
    ? parseTagParam("?tag=" + encodeURIComponent(state.tag ?? activeTag ?? ""))
    : (tag !== undefined ? parseTagParam("?tag=" + encodeURIComponent(tag || "")) : activeTag);
  activeMechanic = state
    ? parseMechanicParam("?mechanic=" + encodeURIComponent(state.mechanic ?? activeMechanic ?? ""))
    : (mechanic !== undefined ? parseMechanicParam("?mechanic=" + encodeURIComponent(mechanic || "")) : activeMechanic);
  populateDirectoryGenres(activeGenre);
  populateDirectoryTopics(activeTopic);
  populateDirectoryTags(activeTag);
  renderDirectory();
  if (!directory.open) {
    directory.showModal();
    directory.scrollTop = 0;
  }
  if (state) {
    const list = $("#directory-list");
    directory.scrollTop = state.sheetScroll ?? 0;
    list.scrollTop = state.scroll;
    [...list.querySelectorAll("button")].find(b=>b.dataset.id===state.selected)?.focus({preventScroll:true});
  }
  directoryAddress();
}
$("#all-apps").onclick = ()=>openDirectory();
$("#games").onclick = ()=>openDirectory("games");
if ($("#random-app")) {
  $("#random-app").onclick = () => {
    const games=visible.filter(touchGame);
    const pick = pickRandomApp(games.length ? games : visible, selected()?.id || "");
    if (pick && touchGame(pick)) return playPick(pick).catch(report);
    if (!pick) return;
    choose("select\t"+pick.id);
    const current = $("#cards").querySelector("[aria-current=true]");
    current?.scrollIntoView({block:"nearest", inline:"nearest"});
  };
}
if ($("#directory-random")) {
  $("#directory-random").onclick = () => {
    const pick = pickRandomApp(filteredDirectoryRows(), selected()?.id || "");
    if (!pick) return;
    selectDirectoryListing(pick.id);
    focusListing();
  };
}
$("#directory-reset").onclick = ()=>{
  cancelSemanticSearch("directory");
  directoryCombobox?.close();
  $("#directory-search").value = "";
  $("#directory-category").value = $("#directory-mode").value = "";
  activeGenre = "";
  activeTopic = "";
  activeTag = "";
  activeMechanic = "";
  if ($("#directory-genre")) $("#directory-genre").value = "";
  if ($("#directory-topic")) $("#directory-topic").value = "";
  if ($("#directory-tag")) $("#directory-tag").value = "";
  syncTaxonomyUrl();
  renderDirectory();
  browse();
  $("#directory-search").focus();
};
directory.onclose = ()=>{
  cancelSemanticSearch("directory");
  directoryCombobox?.close();
  clearTimeout(addressTimer);
  directoryAddress();
};
$("#directory-category").onchange = $("#directory-mode").onchange = renderDirectory;
directoryCombobox = createSearchCombobox({
  input: $("#directory-search"),
  listbox: $("#directory-search-listbox"),
  status: $("#directory-search-status"),
  idPrefix: "directory-search-opt",
  getSuggestions: (q) => getComboboxSuggestions(q, "directory", (x) => !x.hidden),
  onQueryChange: (q) => {
    renderDirectory();
    scheduleSemanticSearch("directory", q, () => {
      if (directory.open && $("#directory-search").value.trim() === q) {
        renderDirectory();
        directoryCombobox?.refresh();
      }
    });
  },
  onSelectApp: (item) => {
    if (!entries().includes(item)) return;
    cancelSemanticSearch("directory");
    cancelSemanticSearch("header");
    directory.close();
    publisher = "";
    tab = "all";
    clearIncompatibleAppFilters(item);
    $("#search").value = $("#platform").value = "";
    browse(item.id);
    $("#detail").scrollIntoView({ block: "start" });
  },
  onSelectFilter: (filter) => applyComboboxFilter(filter, true),
  onSelectAtlas: openAtlasResult,
  onIdShortcut: (raw) => {
    directory.close();
    openIdShortcut?.(raw);
  },
  isSignedIn: canSearchAtlas,
  fetchAtlas: fetchAtlasSuggestions,
  atlasDebounceMs: ATLAS_DEBOUNCE_MS,
});
if ($("#directory-genre")) {
  $("#directory-genre").onchange = () => {
    activeGenre = parseGenreParam("?genre=" + encodeURIComponent($("#directory-genre").value));
    renderDirectory();
    browse();
  };
}
if ($("#directory-topic")) {
  $("#directory-topic").onchange = () => {
    activeTopic = parseTopicParam("?topic=" + encodeURIComponent($("#directory-topic").value));
    syncTaxonomyUrl();
    renderDirectory();
    browse();
  };
}
if ($("#directory-tag")) {
  $("#directory-tag").onchange = () => {
    activeTag = parseTagParam("?tag=" + encodeURIComponent($("#directory-tag").value));
    syncTaxonomyUrl();
    renderDirectory();
    browse();
  };
}
$("#directory-close").onclick = ()=>directory.close();

function filterPublisher(namespace) {
  if (data.window) {
    visitWindow(namespace ? {mode:"publisher",publisher:namespace} : {}).catch(report);
    return;
  }
  publisher = namespace;
  tab = "all";
  activeMood = "";
  activeGenre = "";
  activeTopic = "";
  activeTag = "";
  activeMechanic = "";
  activeMood = "";
  if ($("#directory-genre")) $("#directory-genre").value = "";
  if ($("#directory-topic")) $("#directory-topic").value = "";
  if ($("#directory-tag")) $("#directory-tag").value = "";
  $("#search").value = $("#platform").value = "";
  syncTaxonomyUrl();
  browse();
  const target = $(publisher ? "#clear-publisher" : "#search");
  target.focus({preventScroll:true});
  target.scrollIntoView({block:"center"});
}

const validRoom = /^[a-z0-9][a-z0-9_-]{0,47}$/;
const canShare = () => accounts && !community && !hasOverride(new URL(location.href).searchParams);
function shareTools(params,title,kind) {
  // Build a fresh URL containing only the selected public destination.
  // The live address can also contain search, account, and routing state.
  const url = new URL("/try/store/",location.origin);
  url.search = new URLSearchParams(params);
  const box = el("div",null,"sharing");
  const fallback = el("input");
  fallback.hidden = fallback.readOnly = true;
  fallback.value = url.href;
  fallback.setAttribute("aria-label","Select and copy the link");
  const copy = button(kind==="listing" ? "Copy link" : "Copy "+kind+" link",async ()=>{
    try {
      await navigator.clipboard.writeText(url.href);
      copy.textContent = "Copied";
    } catch {
      // The publisher URL can contain an entire account ID.
      if (personID(params.publisher)) {
        copy.textContent = "Clipboard unavailable";
        return;
      }
      fallback.hidden = false;
      fallback.focus();
      fallback.select();
    }
  },"share-"+kind);
  if (navigator.share) {
    box.append(button("Share",async ()=>{
      try { await navigator.share({title,url:url.href}); }
      catch (e) { if (e.name !== "AbortError") copy.click(); }
    },"send-"+kind));
  }
  box.append(copy,fallback);
  return box;
}

function discussion(room) {
  const box = el("section",null,"discussion");
  box.setAttribute("aria-label","Public discussion");
  const player = (app,extra={})=>"/try/player/?"+new URLSearchParams({app,room,...extra});
  const bar = el("div",null,"conversation");
  const list = el("div",null,"topics");
  list.hidden = true;
  list.id = "topics";
  list.setAttribute("aria-live","polite");
  const preview = button("Recent topics",async ()=>{
    list.hidden = !list.hidden;
    preview.setAttribute("aria-expanded",String(!list.hidden));
    if (list.hidden) return;
    list.textContent = "Loading…";
    try {
      const res = await fetch("/try/graph/api?"+new URLSearchParams({room,topics:"1",limit:"3"}),{
        credentials:"omit",redirect:"error",referrerPolicy:"no-referrer",cache:"no-store",
      });
      if (!res.ok) throw new Error();
      const {items} = await res.json();
      list.replaceChildren();
      for (const item of items) {
        const headline = item.text?.trim().split("\n",1)[0] || "Open topic";
        const post = link(headline.slice(0,140),player("forums",{thread:item.id}));
        post.dir = "auto";
        const row = el("div");
        row.append(post,publisherName(item.actor,true));
        list.append(row);
      }
      if (!items.length) list.textContent = "No topics yet. Open Forums to start one.";
    } catch {
      list.textContent = "Topics unavailable. Open Forums or try again later.";
    }
  },"recent-topics");
  preview.setAttribute("aria-controls","topics");
  preview.setAttribute("aria-expanded","false");
  bar.append(el("strong","Public discussion"),link("Chat ↗",player("irc")),
    link("Forums ↗",player("forums")),link("Activity ↗","/try/store/#activity/room/"+room),preview);
  box.append(bar,list);
  return box;
}

const recentPlayKey = () => key()+"/recent.v2";
let activeMood = "";
function readRecentPlays() {
  try {
    const raw = JSON.parse(localStorage.getItem(recentPlayKey()) || "[]");
    return Array.isArray(raw) ? raw.filter(id => typeof id === "string" && id.trim()) : [];
  } catch { return []; }
}
function recordRecentPlay(id) {
  if (typeof id !== "string" || !id.trim()) return;
  const clean = id.trim();
  const next = [clean, ...readRecentPlays().filter(item => item !== clean)].slice(0, 20);
  try { localStorage.setItem(recentPlayKey(), JSON.stringify(next)); } catch { /* Storage is optional. */ }
}
function effectiveRecentIds() {
  const seen = new Set();
  const out = [];
  for (const id of [...readRecentPlays(), ...activity, ...copies]) {
    if (typeof id !== "string" || !id.trim() || seen.has(id)) continue;
    seen.add(id);
    out.push(id);
  }
  return out;
}
// Public conversations belong in their own document. A nested store
// iframe cannot establish a device session or own Android navigation.
function openConversation(item) {
  if (!accounts || hasOverride(new URLSearchParams(location.search)) ||
      item?.namespace!=="id" || !["irc","forums"].includes(item.id) || item.hidden || !item.launch) return false;
  const room=rooms.get(item.id);
  if (room!=null && !validRoom.test(room)) return false;
  const url=new URL("/try/player/",location.origin);
  url.searchParams.set("app",item.id);
  if (room!=null) url.searchParams.set("room",room);
  recordRecentPlay(item.id);
  location.assign(url);
  return true;
}

function setupHome() {
  const bar=$("header .bar"), tools=$(".tools"), main=$("main");
  if (!bar || !tools || !main || !accounts || hasOverride(new URLSearchParams(location.search))) return;
  document.body.classList.add("public-store");
  const dock=el("nav",null,"quick-links");
  dock.setAttribute("aria-label","Destinations");
  const social=$(".graph-links");
  for (const dest of [bar.querySelector('a[href="/try/super/"]'),...Array.from(social?.querySelectorAll("a")||[]).filter(a=>["/try/player/?app=irc","/try/player/?app=forums"].includes(a.getAttribute("href")))]) {
    if (!dest) continue;
    const appId=new URL(dest.href).searchParams.get("app");
    if (appId) dest.addEventListener("click",()=>recordRecentPlay(appId));
    dock.append(dest);
  }
  const theme=$("#theme-prefs");
  if (theme) theme.textContent="Themes";
  if (theme) dock.append(theme);
  bar.after(dock);
  const tray=el("section",null,"store-settings");
  tray.setAttribute("aria-label","Launchpad settings and tools");
  const title=el("h2","Settings & tools");
  tray.append(title);
  for(const item of [$("#active-profile"),$("#id-save-status"),$("[data-activity-open]"),$("#audio-prefs"),
                    $("#open-id"),$("#manage"),$("#publish"),social,...(data.actor.guest?[]:[$("#account")])]) {
    if(item) tray.append(item);
  }
  tray.append(buildStoreNoticeControls());
  const footer=$("main footer");
  footer.before(tray);
  const dialog=el("dialog",null,"store-sheet");
  dialog.setAttribute("aria-label","Launchpad settings and tools");
  const close=button("Done",()=>dialog.close());
  dialog.append(close);
  dialog.addEventListener("close",()=>footer.before(tray));
  document.body.append(dialog);
  const menu=button("☰",()=>{dialog.append(tray);dialog.showModal()},"store-menu");
  menu.setAttribute("aria-label","Settings and tools");
  menu.setAttribute("aria-haspopup","dialog");
  bar.append(menu);
  if (!data.actor.guest) $("#manage-ids").textContent="Account";
  main.prepend(tools);
  const sort=$("#catalog-sort");
  $(".discover-controls").remove();
  const filters=el("details",null,"store-filters");
  const summary=el("summary","Filters");
  filters.append(summary,sort,$("#platform"));
  tools.append(filters);
  filters.addEventListener("toggle",updateStoreFiltersSummary);
  filters.addEventListener("keydown",e=>{
    if(e.key==="Escape"){filters.open=false;summary.focus()}
  });
}

const STORE_REPO_DEFAULT_LICENSE = "MIT OR Apache-2.0";
const STORE_REPO_DEFAULT_AUTHOR = "developing.today LLC & contributors";
const STORE_REPO_DEFAULT_COPYRIGHT = "Copyright developing.today LLC & contributors to the project.";
const STORE_COMMIT_SHA_RE = /^[0-9a-f]{40}$/;
const STORE_DEFAULT_COMMIT = "cf1e57b238dff7da2bb4ef33a8fcd92c9882cfd2";
let storeNoticeShown = false;
let storeNoticesDialog = null;

function syncStoreNoticeToggle() {
  const cb = $("#hide-first-load-notice");
  if (cb) cb.checked = isFirstLoadNoticeHidden();
}

function resolveStoreSourceCommit() {
  for (const item of entries()) {
    if (typeof item?.sourceCommit === "string" && STORE_COMMIT_SHA_RE.test(item.sourceCommit)) {
      return item.sourceCommit;
    }
  }
  return STORE_DEFAULT_COMMIT;
}

function resolveListingProvenance(x) {
  const license = x?.license || STORE_REPO_DEFAULT_LICENSE;
  const licenseSource = x?.licenseSource || (x?.license ? "app-toml" : "repo-default");
  const author = x?.author || STORE_REPO_DEFAULT_AUTHOR;
  const copyright = x?.copyright || STORE_REPO_DEFAULT_COPYRIGHT;
  const sourceCommit =
    typeof x?.sourceCommit === "string" && STORE_COMMIT_SHA_RE.test(x.sourceCommit)
      ? x.sourceCommit
      : resolveStoreSourceCommit();
  const sourcePath =
    typeof x?.sourcePath === "string" && x.sourcePath.trim() ? x.sourcePath.trim() : null;
  const sourceUrl =
    x?.sourceUrl ||
    (x?.namespace === "id" && sourcePath
      ? `https://github.com/developing-today/code/tree/${sourceCommit}/${sourcePath}`
      : null);
  return {
    license,
    licenseSource,
    licenseUrl: x?.licenseUrl || null,
    author,
    copyright,
    sourceCommit,
    sourcePath,
    sourceUrl,
    upstreamSourceUrl: x?.upstreamSourceUrl || null,
    upstreamRevision: x?.upstreamRevision || null,
    vendorUrl: x?.vendorUrl || null,
    vendorRevision: x?.vendorRevision || null,
  };
}

function renderSourceAndLicenseSection(x) {
  const p = resolveListingProvenance(x);
  const section = el("section", null, "source-license-info");
  section.setAttribute("data-source-license", "");
  section.setAttribute("aria-label", "License and source code");
  section.append(
    facts(
      [
        ["License", p.license + (p.licenseSource === "repo-default" ? " (repo default)" : "")],
        ["Author", p.author],
        ["Copyright", p.copyright],
      ],
      "license-facts",
    ),
  );
  const safeUpstreamUrl = safeHttpUrl(p.upstreamSourceUrl)?.href || null;
  const repoUrl = safeHttpUrl(p.sourceUrl)?.href || null;
  const trueSourceUrl = safeUpstreamUrl || repoUrl;
  const vendorUrl = safeHttpUrl(p.vendorUrl)?.href || null;
  if (trueSourceUrl || vendorUrl) {
    const linksBox = el("div", null, "source-links");
    linksBox.setAttribute("data-source-links", "");
    linksBox.style.display = "flex";
    linksBox.style.flexDirection = "column";
    linksBox.style.gap = "4px";
    if (trueSourceUrl) {
      const row = el("p");
      row.setAttribute("data-link-role", "true-source");
      row.append(document.createTextNode("True Source: "));
      const a = link(
        safeUpstreamUrl ? "Upstream source directory ↗" : "Source code directory ↗",
        trueSourceUrl,
      );
      if (a) {
        a.setAttribute("data-notice-link", "true-source");
        a.setAttribute("data-commit-sha", safeUpstreamUrl ? (p.upstreamRevision || p.sourceCommit || "") : (p.sourceCommit || ""));
        row.append(a);
      }
      linksBox.append(row);
    }
    if (vendorUrl) {
      const row = el("p");
      row.setAttribute("data-link-role", "vendor-mirror");
      row.append(document.createTextNode("Vendor Mirror: "));
      const a = link("Vendor mirror (commit-pinned) ↗", vendorUrl);
      if (a) {
        a.setAttribute("data-notice-link", "vendor-mirror");
        a.setAttribute("data-commit-sha", p.vendorRevision || "");
        row.append(a);
      }
      linksBox.append(row);
    }
    if (safeUpstreamUrl && repoUrl && repoUrl !== trueSourceUrl) {
      const row = el("p");
      row.setAttribute("data-link-role", "repo-integration");
      row.append(document.createTextNode("In-repo integration: "));
      const a = link("Repository directory ↗", repoUrl);
      if (a) {
        a.setAttribute("data-commit-sha", p.sourceCommit || "");
        row.append(a);
      }
      linksBox.append(row);
    }
    section.append(linksBox);
  }
  return section;
}

function openStoreNoticesDialog(appListing) {
  if (!storeNoticesDialog) {
    storeNoticesDialog = el("dialog", null, "store-notices-dialog");
    storeNoticesDialog.id = "store-notices-dialog";
    storeNoticesDialog.setAttribute("aria-label", "Third-Party Credits and License Notices");
    const closeBtn = button("Close", () => storeNoticesDialog.close());
    const mount = el("div", null, "store-notices-mount");
    storeNoticesDialog.append(closeBtn, mount);
    document.body.append(storeNoticesDialog);
  }
  const mount = storeNoticesDialog.querySelector(".store-notices-mount");
  const p = appListing ? resolveListingProvenance(appListing) : null;
  const noticeOpts = appListing
    ? {
        appNotice: {
          id: appListing.id,
          title: appListing.title || appListing.id,
          license: p.license,
          author: p.author,
          copyright: p.copyright,
          sourceUrl: p.sourceUrl,
          upstreamSourceUrl: p.upstreamSourceUrl,
          upstreamRevision: p.upstreamRevision,
          sourceCommit: p.sourceCommit,
          vendorUrl: p.vendorUrl,
          vendorRevision: p.vendorRevision,
          licenseSource: p.licenseSource,
        },
      }
    : {};
  if (mount) {
    mount.replaceChildren(renderNoticesDom(buildRegistryFallbackNotices(), document, noticeOpts));
    void loadNotices("/try/platforms/notices/")
      .then((list) => {
        if (mount.isConnected) {
          mount.replaceChildren(renderNoticesDom(list, document, noticeOpts));
        }
      })
      .catch(() => {});
  }
  if (!storeNoticesDialog.open) {
    storeNoticesDialog.showModal?.();
  }
}

function buildStoreNoticeControls() {
  const wrap = el("div", null, "store-notice-controls");
  const label = el("label", null, "notice-pref-toggle");
  label.setAttribute("data-first-load-notice-toggle", "");
  const cb = document.createElement("input");
  cb.type = "checkbox";
  cb.id = "hide-first-load-notice";
  cb.checked = isFirstLoadNoticeHidden();
  cb.addEventListener("change", () => setFirstLoadNoticeHidden(cb.checked));
  label.append(cb, document.createTextNode(" Hide first-load notices"));
  const creditsBtn = button("Credits & Licenses", () => openStoreNoticesDialog(selected()), "store-credits-btn");
  wrap.append(label, creditsBtn);
  return wrap;
}

function updateStoreFiltersSummary() {
  const filters = $(".store-filters");
  if (!filters) return;
  const count = [$("#platform").value, activeMood, activeGenre, activeTopic, activeTag, activeMechanic].filter(Boolean).length;
  filters.querySelector("summary").textContent = filters.open ? "Done" :
    count ? "Filters ("+count+")" : $("#catalog-sort").value !== "recommended" ? "Filters •" : "Filters";
}

function renderActiveFilters() {
  updateStoreFiltersSummary();
  const strip = $("#active-filters");
  if (!strip) return;
  strip.replaceChildren();
  const remove = (kind, label, clear) => {
    const chip = button(kind+" · "+label+" ×", () => {
      clear();
      browse();
      (strip.querySelector("button") || $("#search")).focus();
    });
    chip.setAttribute("aria-label", "Remove " + kind.toLowerCase() + " filter " + label);
    strip.append(chip);
  };
  const mood = MOOD_CHIPS.find(chip=>chip.id===activeMood);
  if (mood) remove("Mood", mood.label, () => { activeMood = ""; });
  const platform = $("#platform");
  if (platform.value) remove("Availability", platform.selectedOptions[0].text, () => { platform.value = ""; });
  strip.hidden = !strip.childElementCount;
}

function jumpToListing(id, scroll = true) {
  if (!id) return;
  publisher = "";
  tab = "all";
  activeMood = "";
  activeGenre = "";
  activeTopic = "";
  activeTag = "";
  activeMechanic = "";
  if ($("#directory-genre")) $("#directory-genre").value = "";
  if ($("#directory-topic")) $("#directory-topic").value = "";
  if ($("#directory-tag")) $("#directory-tag").value = "";
  $("#search").value = $("#platform").value = "";
  syncTaxonomyUrl();
  browse(id);
  if (scroll) focusListing();
}
function ensureDiscoveryChrome() {
  const tools = $(".tools");
  if (tools && !$("#mood-chips")) {
    const strip = el("div", null, "mood-chips");
    strip.id = "mood-chips";
    strip.setAttribute("role", "group");
    strip.setAttribute("aria-label", "Filter by playtime or mood");
    for (const chip of MOOD_CHIPS) {
      const b = el("button", chip.label, "mood-chip");
      b.type = "button";
      b.id = "mood-" + chip.id;
      b.dataset.mood = chip.id;
      b.setAttribute("aria-pressed", String(activeMood === chip.id));
      b.onclick = () => {
        activeMood = activeMood === chip.id ? "" : chip.id;
        browse();
      };
      strip.append(b);
    }
    installFilterArrowNav(strip, "button[data-mood]");
    const filters=$(".store-filters");
    if(filters)filters.append(strip);else tools.after(strip);
  }
  const moodStrip = $("#mood-chips");
  if (moodStrip && !$("#taxonomy-bar")) {
    const bar = el("div", null, "taxonomy-bar");
    bar.id = "taxonomy-bar";
    bar.setAttribute("role", "region");
    bar.setAttribute("aria-label", "Filter catalog by topic or tag");
    const topicSelect = el("select");
    topicSelect.id = "list-topic";
    topicSelect.setAttribute("aria-label", "Filter list by topic");
    topicSelect.onchange = () => {
      activeTopic = parseTopicParam("?topic=" + encodeURIComponent(topicSelect.value));
      if ($("#directory-topic")) $("#directory-topic").value = activeTopic;
      syncTaxonomyUrl();
      browse();
    };
    const tagSelect = el("select");
    tagSelect.id = "list-tag";
    tagSelect.setAttribute("aria-label", "Filter list by tag");
    tagSelect.onchange = () => {
      activeTag = parseTagParam("?tag=" + encodeURIComponent(tagSelect.value));
      if ($("#directory-tag")) $("#directory-tag").value = activeTag;
      syncTaxonomyUrl();
      browse();
    };
    const pills = el("div", null, "active-filter-pills");
    pills.id = "active-taxonomy-pills";
    pills.hidden = true;
    bar.append(topicSelect, tagSelect);
    moodStrip.after(bar);
    // Keep active taxonomy pills outside collapsed <details class="store-filters">
    // in public-store mode so visitors always see and can clear active filters.
    if ($(".store-filters")) tools.after(pills);
    else bar.append(pills);
  }
  const layout = $(".layout");
  if (layout && !$("#daily-challenge")) {
    const daily = el("section", null, "daily-challenge");
    daily.id = "daily-challenge";
    daily.setAttribute("aria-label", "Daily featured challenge");
    daily.hidden = true;
    layout.before(daily);
  }
}
function fillShelf(section, heading, items, browseAll) {
  section.hidden = !items.length;
  section.replaceChildren();
  if (!items.length) return;
  const head = el("div",null,"shelf-heading");
  head.append(el("strong",heading,"because-title"));
  if (browseAll) head.append(button("See all",browseAll,"all-races"));
  const row = el("div",null,"because-row");
  for (const item of items) {
    const card = button("",()=>playPick(item),"","because-card");
    card.dataset.pick=item.id;
    const label = el("span");
    const hint = ({"windward":"Sailboat racing","summit-circuit":"Mountain racing","skyline-roll":"Sky roads","powder-gates":"Downhill skiing","powerboat":"Powered boat racing","super":"Social hotel"})[item.id] || item.primaryGenre || category(item);
    label.append(el("strong",item.title),el("small",resumable(item)?"Resume":hint));
    card.append(artwork(item,true),label);
    row.append(card);
  }
  section.append(head,row);
}

function touchGame(x) {
  return x?.gameControls === true && recommendable(x) && (isGame(x) || x.id==="super");
}
function discoveryPicks() {
  // Chat and Forums are destinations. Opening them shouldn't train
  // the game shelf to promote utilities or unexplored terminal apps.
  const games=entries().filter(touchGame);
  return recommendations(games,effectiveRecentIds());
}
async function playPick(item) {
  if (touchGame(item) && item.shards===1 && visible.some(x=>x.id===item.id)) {
    send("select\t"+item.id);
    show();
    return launch(item,1);
  }
  if (!openConversation(item)) jumpToListing(item.id);
}

function renderActiveTaxonomyPills() {
  const pills = $("#active-taxonomy-pills");
  if (!pills) return;
  const active = [];
  if (activeGenre) active.push(["Genre", genreDisplayLabel(activeGenre), () => { activeGenre = ""; if ($("#directory-genre")) $("#directory-genre").value = ""; syncTaxonomyUrl(); browse(); }]);
  if (activeTopic) active.push(["Topic", taxonomyDisplayLabel(activeTopic), () => { activeTopic = ""; if ($("#directory-topic")) $("#directory-topic").value = ""; syncTaxonomyUrl(); browse(); }]);
  if (activeTag) active.push(["Tag", taxonomyDisplayLabel(activeTag), () => { activeTag = ""; if ($("#directory-tag")) $("#directory-tag").value = ""; syncTaxonomyUrl(); browse(); }]);
  if (activeMechanic) active.push(["Mechanic", taxonomyDisplayLabel(activeMechanic), () => { activeMechanic = ""; syncTaxonomyUrl(); browse(); }]);
  pills.hidden = active.length === 0;
  pills.replaceChildren(
    ...active.map(([kind, label, clear]) => {
      const pill = button(`${kind}: ${label} ×`, clear, "", "active-filter-pill");
      pill.setAttribute("aria-label", `Clear ${kind.toLowerCase()} filter: ${label}`);
      return pill;
    }),
  );
}

function renderDiscoveryChrome(picks) {
  ensureDiscoveryChrome();
  populateDirectoryTopics(activeTopic);
  populateDirectoryTags(activeTag);
  renderActiveTaxonomyPills();
  updateStoreFiltersSummary();
  syncPressedStates(
    document.querySelectorAll("#mood-chips button[data-mood]"),
    b => activeMood === b.dataset.mood,
  );
  const dailyEl = $("#daily-challenge");
  const hasActiveFilter = Boolean(publisher || activeMood || activeGenre || activeTopic || activeTag || activeMechanic || $("#platform").value || $("#search").value.trim());
  if (dailyEl) {
    const challenge = tab==="all" && !hasActiveFilter
      ? dailyFeaturedChallenge(data.listings.filter(touchGame)) : null;
    if (!challenge) {
      dailyEl.hidden = true;
      dailyEl.replaceChildren();
    } else {
      dailyEl.hidden = false;
      const meta = el("div", null, "daily-challenge-meta");
      meta.append(el("small", challenge.label), el("strong", challenge.title));
      const links = el("div", null, "daily-challenge-actions");
      links.append(button("Play now", () => playPick(challenge.item), "daily-challenge-open", "primary"));
      const superUrl = superDeepLink(challenge.item);
      if (superUrl) {
        const sLink = link("Visit in Super", superUrl);
        sLink.className = "action-link super-link";
        links.append(sLink);
      }
      const hasReplay = isReplayCapable(challenge.item, sessionRows(challenge.item).some(r => r.tags.includes("replay")));
      if (hasReplay) {
        const rLink = link("Watch all runs", replayOverlayURL(challenge.item, true));
        rLink.className = "action-link replay-link";
        links.append(rLink);
      }
      dailyEl.replaceChildren(meta, links);
    }
  }
  const discover = tab==="all" && !hasActiveFilter;
  const shelfEl=$("#because-shelf"), races=$("#racing-shelf");
  if (shelfEl) fillShelf(shelfEl,picks.source ? "For you · After "+picks.source.title : "Recommended for you",discover?picks.items:[]);
  if (races) {
    const games=discover?entries().filter(x=>racing(x)&&touchGame(x)):[];
    games.sort((a,b)=>(RACE_TITLES.indexOf(a.id)+1||100)-(RACE_TITLES.indexOf(b.id)+1||100));
    fillShelf(races,"Racing & sailing",games,()=>openDirectory("racing-sailing"));
  }
}

let collectionsCache = null;
let activeCollectionId = "";
let collectionStatus = "";
const shareFallbackUrls = new Map();

function readCollections() {
  if (collectionsCache) return collectionsCache;
  try {
    const raw = JSON.parse(localStorage.getItem(COLLECTIONS_STORAGE_KEY) || "[]");
    if (Array.isArray(raw)) {
      const valid = [];
      for (const entry of raw) {
        try { valid.push(decodeCollectionObject(entry)); } catch { /* Skip corrupt entry. */ }
        if (valid.length >= MAX_COLLECTIONS) break;
      }
      collectionsCache = valid;
    } else {
      collectionsCache = [];
    }
  } catch {
    collectionsCache = [];
  }
  if (!activeCollectionId && collectionsCache.length) activeCollectionId = collectionsCache[0].id;
  return collectionsCache;
}

function writeCollections(next) {
  collectionsCache = next.slice(0, MAX_COLLECTIONS);
  if (!collectionsCache.some(c => c.id === activeCollectionId)) {
    activeCollectionId = collectionsCache[0]?.id || "";
  }
  try {
    localStorage.setItem(COLLECTIONS_STORAGE_KEY, JSON.stringify(collectionsCache));
    globalThis.idSaveChanged?.("app", COLLECTIONS_STORAGE_KEY);
  } catch {
    collectionStatus = "Device storage unavailable; changes last for this tab.";
  }
}

function upsertCollection(col) {
  const list = readCollections().slice();
  const idx = list.findIndex(item => item.id.toLowerCase() === col.id.toLowerCase());
  if (idx >= 0) list[idx] = col;
  else {
    if (list.length >= MAX_COLLECTIONS) throw new RangeError(`Limit of ${MAX_COLLECTIONS} collections reached.`);
    list.unshift(col);
  }
  activeCollectionId = col.id;
  writeCollections(list);
}

function addItemToActiveCollection(itemId) {
  const list = readCollections().slice();
  let target = list.find(c => c.id === activeCollectionId) || list[0];
  if (!target) {
    target = createCollection({ title: "My collection", items: [itemId], owner: data?.actor?.guest ? "local" : data?.actor?.id });
    upsertCollection(target);
    collectionStatus = `Created "${target.title}" with ${itemId}.`;
  } else {
    const updatedCol = addToCollection(target, itemId);
    upsertCollection(updatedCol);
    collectionStatus = `Saved ${itemId} to "${updatedCol.title}" (${updatedCol.items.length}/${MAX_COLLECTION_ITEMS}).`;
  }
  renderCollectionsChrome();
  const panel = $("#collections-panel");
  if (panel) panel.open = true;
}

function ensureCollectionsChrome() {
  const layout = $(".layout");
  if (!layout || $("#collections-panel")) return;
  const panel = el("details", null, "collections-panel");
  panel.id = "collections-panel";
  const summary = el("summary", "Collections & portable saves");
  const body = el("div", null, "collections-body");
  body.id = "collections-body";
  panel.append(summary, body);
  layout.after(panel);
}

function renderCollectionsChrome() {
  ensureCollectionsChrome();
  const body = $("#collections-body");
  if (!body) return;
  const cols = readCollections();
  const createRow = el("form", null, "collections-create");
  const titleInput = el("input");
  titleInput.id = "collection-title";
  titleInput.placeholder = "New collection title";
  titleInput.maxLength = 80;
  titleInput.setAttribute("aria-label", "Collection title");
  const descInput = el("input");
  descInput.id = "collection-desc";
  descInput.placeholder = "Optional note";
  descInput.maxLength = 280;
  descInput.setAttribute("aria-label", "Collection description");
  const createBtn = el("button", "Create", "primary");
  createBtn.type = "submit";
  createRow.onsubmit = event => {
    event.preventDefault();
    try {
      const col = createCollection({
        title: titleInput.value,
        description: descInput.value,
        owner: data?.actor?.guest ? "local" : data?.actor?.id,
      });
      upsertCollection(col);
      collectionStatus = `Created collection "${col.title}".`;
      renderCollectionsChrome();
    } catch (err) {
      collectionStatus = err.message;
      renderCollectionsChrome();
    }
  };
  createRow.append(titleInput, descInput, createBtn);

  const listWrap = el("div", null, "collections-list");
  if (!cols.length) {
    listWrap.append(el("small", "No collections yet. Create one or click + Collection on any app."));
  } else {
    for (const col of cols) {
      const card = el("section", null, "collection-card");
      card.dataset.collectionId = col.id;
      if (col.id === activeCollectionId) card.classList.add("is-active");
      const head = el("div", null, "collection-head");
      const nameBtn = button(col.title, () => {
        activeCollectionId = col.id;
        renderCollectionsChrome();
      }, "", "collection-select");
      head.append(nameBtn, el("small", `${col.items.length}/${MAX_COLLECTION_ITEMS}`));
      const shareFallback = el("input");
      shareFallback.readOnly = true;
      shareFallback.className = "collection-share-out";
      shareFallback.setAttribute("aria-label", "Share link for " + col.title);
      const savedShare = shareFallbackUrls.get(col.id) || "";
      shareFallback.hidden = !savedShare;
      shareFallback.value = savedShare;
      const cur = selected();
      if (cur && !cur.hidden) {
        head.append(button("+ Current", () => {
          const updatedCol = addToCollection(col, cur.id);
          upsertCollection(updatedCol);
          collectionStatus = `Added ${cur.id} to "${updatedCol.title}".`;
          renderCollectionsChrome();
        }, "", "collection-add-current"));
      }
      const shareBtn = button("Share", async () => {
        const frag = encodeCollectionShareFragment(col);
        const url = new URL("/try/store/" + frag, location.origin).href;
        try {
          await navigator.clipboard.writeText(url);
          shareFallbackUrls.delete(col.id);
          collectionStatus = `Copied share link for "${col.title}".`;
        } catch {
          shareFallbackUrls.set(col.id, url);
          collectionStatus = `Copy the share link for "${col.title}" below.`;
        }
        renderCollectionsChrome();
      }, "", "collection-share");
      const delBtn = button("Delete", () => {
        shareFallbackUrls.delete(col.id);
        writeCollections(readCollections().filter(c => c.id !== col.id));
        collectionStatus = `Removed collection "${col.title}".`;
        renderCollectionsChrome();
      }, "", "collection-delete");
      head.append(shareBtn, delBtn);
      card.append(head);
      if (col.description) card.append(el("small", col.description, "collection-desc"));
      const chips = el("div", null, "collection-items");
      if (!col.items.length) {
        chips.append(el("small", "Empty collection"));
      } else {
        for (const itemId of col.items) {
          const chip = el("span", null, "collection-item");
          chip.append(
            button(itemId, () => jumpToListing(itemId), "", "collection-jump"),
            button("×", () => {
              const updatedCol = removeFromCollection(col, itemId);
              upsertCollection(updatedCol);
              collectionStatus = `Removed ${itemId} from "${updatedCol.title}".`;
              renderCollectionsChrome();
            }, "", "collection-remove"),
          );
          chips.append(chip);
        }
      }
      card.append(chips, shareFallback);
      listWrap.append(card);
    }
  }

  const ioRow = el("div", null, "collections-io");
  const importInput = el("input");
  importInput.id = "collection-import";
  importInput.placeholder = "Paste #collection=… link or portable saves JSON";
  importInput.setAttribute("aria-label", "Import collection share link or portable saves JSON");
  const importBtn = button("Import", () => {
    const raw = importInput.value.trim();
    if (!raw) return;
    try {
      if (raw.includes("#collection=") || raw.startsWith("collection=")) {
        const col = decodeCollectionShareFragment(raw);
        upsertCollection(col);
        collectionStatus = `Imported collection "${col.title}" (${col.items.length} items).`;
      } else {
        const bundle = importPortableSaves(raw);
        for (const col of bundle.collections) upsertCollection(col);
        if (bundle.recentIds.length) {
          const merged = [...new Set([...bundle.recentIds, ...readRecentPlays()])].slice(0, 20);
          try { localStorage.setItem(recentPlayKey(), JSON.stringify(merged)); } catch { /* Storage optional. */ }
        }
        collectionStatus = `Imported ${bundle.collections.length} collections and ${bundle.recentIds.length} recent apps.`;
      }
      renderCollectionsChrome();
    } catch (err) {
      collectionStatus = `Import failed: ${err.message}`;
      renderCollectionsChrome();
    }
  }, "collection-import-btn");
  const exportBtn = button("Export saves", async () => {
    try {
      const bundle = exportPortableSaves({ collections: readCollections(), recentIds: readRecentPlays() });
      const json = JSON.stringify(bundle, null, 2);
      const blob = new Blob([json], { type: "application/json" });
      if (!(await tryNativeDownload({ blob, filename: "id-launchpad-saves.json", mime: "application/json" }))) {
        const a = el("a");
        a.href = URL.createObjectURL(blob);
        a.download = "id-launchpad-saves.json";
        a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 30000);
      }
      collectionStatus = `Exported ${bundle.collections.length} collections and ${bundle.recentIds.length} recent apps.`;
      renderCollectionsChrome();
    } catch (err) {
      collectionStatus = `Export failed: ${err.message}`;
      renderCollectionsChrome();
    }
  }, "collection-export-btn");
  ioRow.append(importInput, importBtn, exportBtn);

  const statusLine = el("small", collectionStatus, "collections-status");
  statusLine.setAttribute("role", "status");
  body.replaceChildren(createRow, listWrap, ioRow, statusLine);
}

function browse(prefer = app.snapshot()) {
  scanCopies();
  const picks = discoveryPicks();
  renderDiscoveryChrome(picks);
  renderActiveFilters();
  const scope = $("#platform").value;
  const available = [...availability,...modeFilters].find(([,value])=>value===scope)?.[2] ??
    (x=>{
      if (!scope) return true;
      const target = scope.slice(5);
      return asArray(x?.platforms).some(p => typeof p === "string" && (p === target || platformDisplayName(p) === target));
    });
  const query = $("#search").value.trim().toLowerCase();
  const library = $("#shelf");
  library.hidden = tab !== "saved";
  const signedIn = !data.actor.guest;
  const shelfButtons = library.querySelectorAll("button[data-shelf]");
  for (const b of shelfButtons) {
    b.hidden = !signedIn && !["saved","device"].includes(b.dataset.shelf);
    if (b.dataset.shelf === "updates") b.textContent = "Updates · "+data.listings.filter(updated).length;
  }
  syncPressedStates(shelfButtons, b => b.dataset.shelf === shelf);
  $("#sync-label").textContent = shelf === "device" ? "Apps with progress cached locally for this ID (synced on Cloudflare)." :
    !signedIn ? (document.body.hasAttribute("data-private-saves") ? "Bookmarks sync to your device ID on Cloudflare while signed out." : "Guest bookmarks are cached in this browser.") :
    shelf === "following" ? "All releases from publishers you follow. Your follows are private to this ID." :
    shelf === "published" ? "Releases you can update under your ID or a group." :
    shelf === "updates" ? "Saved releases whose version or package changed." :
    "Bookmarks sync to this ID on Cloudflare. Switch IDs to see another library.";
  const banner = $("#publisher");
  banner.hidden = !publisher;
  banner.replaceChildren();
  if (publisher) {
    const identity = el("span",null,"path");
    identity.append(publisherName(publisher,true));
    banner.append(el("strong","Publisher"),identity,
      button("All publishers",()=>filterPublisher(""),"clear-publisher"));
    if (canShare()) banner.append(shareTools({publisher},personID(publisher) ? "Launchpad publisher" : "Publisher · "+publisher,"publisher"));
  }
  const sort = $("#catalog-sort")?.value || "recommended";
  const candidates = data.listings.filter(x=>
    (!publisher || (publisher === x.namespace && !x.hidden)) &&
    matchesBrowseTab(tab, x, onShelf(x), featuredListing(x)) &&
    available(x) &&
    matchesMood(x, activeMood) &&
    matchesGenreFilter(x, activeGenre) &&
    matchesTopicFilter(x, activeTopic) &&
    matchesTagFilter(x, activeTag) &&
    matchesMechanicFilter(x, activeMechanic)
  );
  visible = rankCatalogQuery(candidates, query, "header", listingOrder(sort, picks.items));
  send("clear");
  for (const x of visible) send("add\t" + x.id + "\t" + String(x.title ?? "").replace(/[\t\r\n]/g," "));
  if (visible.some(x=>x.id === prefer)) send("select\t"+prefer);
  $("#all-apps").textContent = data.window ? "Apps on this page" : "All apps · "+entries().length;
  windowStatus?.();
  $("#all-apps").disabled = $("#games").disabled = false;
  if ($("#random-app")) $("#random-app").disabled = visible.length === 0;
  $("#count").hidden = visible.length === entries().length;
  $("#count").textContent = visible.length + (visible.length === 1 ? " release" : " releases");
  const cardsContainer = $("#cards");
  const superEntry = entries().find(item => String(item?.id || "").trim().toLowerCase() === "super");
  const parentEl = cardsContainer?.parentNode;
  if (parentEl && typeof document?.createElement === "function") {
    let hero = parentEl.querySelector?.("#super-pinned-hero");
    if (superEntry) {
      if (!hero) {
        hero = document.createElement("button");
        hero.type = "button";
        hero.id = "super-pinned-hero";
        hero.className = "super-pinned-hero featured-card";
        hero.dataset.id = superEntry.id;
        hero.setAttribute("aria-label", "Super — Pinned live hub");
        const badge = el("span", "PINNED · LIVE HUB", "super-hero-badge");
        const titleEl = el("strong", "Super");
        const subEl = el("small", "Enter the live hub, cabinets & shared rooms");
        hero.append(badge, titleEl, subEl);
        hero.onclick = () => {
          openConversation(superEntry) || choose("select\t" + superEntry.id);
        };
        parentEl.insertBefore(hero, cardsContainer);
      }
      hero.hidden = false;
    } else if (hero) {
      hero.hidden = true;
    }
  }
  cardsContainer.replaceChildren(...visible.map(x=>{
    const b = button("",()=>openConversation(x)||choose("select\t"+x.id));
    b.dataset.id = x.id;
    const isFeatured = featuredListing(x);
    if (isFeatured) b.classList.add("featured-card");
    const art = artwork(x,true);
    if (isFeatured) art.append(el("span",null,"preview-strip"));
    const label = el("span", null, "card-label");
    const caption = privateRelease(x) ? "Private preview" :
      x.namespace !== "id" ? (x.launch ? "Publisher site" : "Download only") :
      isOfficialPlatformListing(x) ? "Browser platform" :
      isOfficialCartridgeMachineListing(x) ? "Cartridge machine" :
      isOfficialFixtureSubsetListing(x) ? "Fixture preview" : category(x);
    const titleRow = el("strong",x.title);
    const subtitle = el("small",resumable(x) ? "Resume · "+caption : caption);
    if (x.namespace !== "id") subtitle.append(" · ",publisherName(x.namespace));
    label.append(titleRow);
    appendCardBadges(label, x, { includeVerified: true });
    label.append(subtitle);
    const statSummary = cardStatsSummary(x);
    if (statSummary) label.append(el("small", statSummary, "card-stats"));
    b.append(art, label);
    if (updated(x)) b.append(el("span","New","star"));
    else if (x.featured) b.append(el("span","★","star"));
    return b;
  }));
  revealCovers();
  syncPressedStates(document.querySelectorAll("[data-tab]"), b => tab === b.dataset.tab);
  $("#step-listing").hidden = visible.length < 2;
  $("#prev").disabled = $("#next").disabled = visible.length < 2;
  show();
  renderCollectionsChrome();
  const cards = $("#cards"), current = cards.querySelector("[aria-current=true]");
  if (current) {
    const parent = cards.getBoundingClientRect(), rect = current.getBoundingClientRect();
    if (rect.left < parent.left || rect.right > parent.right) cards.scrollLeft += rect.left - parent.left;
    if (rect.top < parent.top || rect.bottom > parent.bottom) cards.scrollTop += rect.top - parent.top;
  }
}

function choose(command) {
  send(command);
  show();
  $("#cards [aria-current=true]")?.scrollIntoView({block:"nearest",inline:"nearest"});
}
function markdown(page) {
  const box = el("details");
  box.append(el("summary",page.title));
  for (const line of page.markdown.split("\n")) {
    const h = line.match(/^(#{1,3})\s+(.*)/);
    const row = el(h ? "h"+(h[1].length+2) : "p");
    for (const part of (h ? h[2] : line.replace(/^[-*] /,"• ")).split(/(\*\*[^*]+\*\*|\x60[^\x60]+\x60)/g)) {
      if (part.startsWith("**") && part.endsWith("**")) row.append(el("strong",part.slice(2,-2)));
      else if (part.startsWith("\x60") && part.endsWith("\x60")) row.append(el("code",part.slice(1,-1)));
      else row.append(part);
    }
    box.append(row);
  }
  return box;
}
function storageAvailable() {
  try { return !!window.localStorage; } catch { return false; }
}
function facts(rows,cls="facts") {
  const dl = el("dl",null,cls);
  for (const [name,value] of rows) {
    const cell = el("div");
    cell.append(el("dt",name),el("dd",value || (value === 0 ? "0" : "—")));
    dl.append(cell);
  }
  return dl;
}
// BEGIN_STATS_HELPERS
const STATS_FOOTNOTE = "Unique users count signed-in accounts. Total opens include guests. Hours played are server-timed from active sessions (90-second lease window). Public replays count consented finished runs.";
function cleanStatCount(value) {
  const n = Number(value);
  if (!Number.isFinite(n) || n <= 0) return 0;
  return Math.round(n);
}
function cleanPlayHours(hours) {
  const n = Number(hours);
  if (!Number.isFinite(n) || n <= 0) return 0;
  return Math.round(n * 10) / 10;
}
function formatStatCount(value) {
  return cleanStatCount(value).toLocaleString("en-US");
}
function formatPlayHours(hours) {
  const rounded = cleanPlayHours(hours);
  return (Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1)) + "h";
}
function formatPlayTime(x) {
  const playHours = cleanPlayHours(x?.playHours);
  const playMs = Number(x?.playMs);
  const rawMinutes = Number(x?.playMinutes);
  const playMinutes = Number.isFinite(rawMinutes) && rawMinutes > 0
    ? Math.floor(rawMinutes)
    : (Number.isFinite(playMs) && playMs > 0 ? Math.floor(playMs / 60_000) : 0);
  if (playHours >= 1) return formatPlayHours(playHours);
  if (playMinutes >= 60) return formatPlayHours(playMinutes / 60);
  if (playMinutes > 0) return playMinutes + "m";
  if (Number.isFinite(playMs) && playMs > 0) return "<1m";
  if (playHours > 0) return formatPlayHours(playHours);
  return "0h";
}
const statRows = x => [
  ["Unique users", formatStatCount(x?.users)],
  ["Total opens", formatStatCount(x?.opens)],
  ["Hours played", formatPlayTime(x)],
  ["Public replays", formatStatCount(x?.replays)],
  ["Active now", formatStatCount(x?.active)],
  ["Peak active", formatStatCount(x?.peak)],
  ["Peak in one shard", formatStatCount(x?.shardPeak)],
  ["Downloads", formatStatCount(x?.downloads)],
];
function cardStatsSummary(x) {
  if (!x) return "";
  const parts = [];
  const active = cleanStatCount(x.active);
  const opens = cleanStatCount(x.opens);
  const users = cleanStatCount(x.users);
  const playTime = formatPlayTime(x);
  const replays = cleanStatCount(x.replays);
  if (active > 0) parts.push(formatStatCount(active) + " live");
  if (opens > 0) parts.push(formatStatCount(opens) + (opens === 1 ? " open" : " opens"));
  else if (users > 0) parts.push(formatStatCount(users) + (users === 1 ? " user" : " users"));
  if (playTime !== "0h") parts.push(playTime + " played");
  if (replays > 0) parts.push(formatStatCount(replays) + (replays === 1 ? " replay" : " replays"));
  return parts.slice(0, 3).join(" · ");
}
function syncCardStats(cardBtn, x, createEl) {
  if (!cardBtn) return;
  const summary = cardStatsSummary(x);
  let statNode = cardBtn.querySelector(".card-stats");
  if (summary) {
    if (!statNode) {
      const make = createEl ?? el;
      statNode = make("small", summary, "card-stats");
      const label =
        cardBtn.querySelector(".card-label") ??
        [...(cardBtn.children ?? [])].find(
          node => node.tagName === "SPAN" && !node.classList?.contains("star"),
        );
      label?.append(statNode);
    } else {
      statNode.textContent = summary;
    }
  } else {
    statNode?.remove();
  }
}
// END_STATS_HELPERS
const otherHosts = {
  "roc-world":"Plaza World", "roc-stdio":"Terminal", "roc-html":"HTML",
  "roc-gemini":"Gemini", "roc-gopher":"Gopher", "roc-telnet":"Telnet", "roc-ssh":"SSH",
  "roc-web-wasm":"Web",
};

function modeGuide(x) {
  const rows = sessionRows(x);
  if (!rows.length) return;
  const panel = el("details",null,"session-modes");
  const filter = $("#platform").value;
  panel.open = modeFilters.some(([,value,test])=>filter===value && test(x));
  panel.append(el("summary","Who runs it and what can I check?"));
  for (const {title,tags,scope} of rows) {
    const row = el("section");
    if (tags.some(tag=>"@"+tag===filter)) row.className = "matched-mode";
    row.append(el("strong",title),el("small",tags.map(tag=>modeNames.get(tag)).join(" · ")),el("p",scope));
    panel.append(row);
  }
  panel.append(el("p","Pure rules give the same result for the same starting state and inputs on the same build. A replay checks those recorded inputs. It cannot prove who played or whether any inputs were withheld. Impure steps read or change outside state.","mode-key"));
  return panel;
}

// Only a separately provisioned top-level host imports the private player.
// Nothing in the URL, listing or API response supplies a connection.
const checklistHost = document.body.hasAttribute("data-private-checklist");
const approvedHost = document.body.hasAttribute("data-private-approved");
const privateStoreHost = checklistHost !== approvedHost &&
  window === top && !community && !hasOverride(new URL(location.href).searchParams);
let releaseStage, selectedRelease;
function privateRelease(x) {
  return releaseStage && x.namespace !== "id" && !data.actor.guest && !x.hidden &&
    releaseStage.reader === data.actor.id && releaseStage.matches(x);
}
export function attachPrivateRelease(stage) {
  if (!privateStoreHost || releaseStage || stage.mode !== (approvedHost ? "approved" : "checklist") ||
      !(stage.signal instanceof AbortSignal) ||
      stage.signal.aborted) throw Error("private-store-required");
  releaseStage = stage;
  const detach = () => {
    if (releaseStage !== stage) return;
    stage.signal.removeEventListener("abort",detach);
    releaseStage = undefined;
    selectedRelease?.abort();
    if (app && data && visible) browse();
  };
  stage.signal.addEventListener("abort",detach,{ once:true });
  if (app && data && visible) browse();
  return detach;
}

// BEGIN_NON_PLATFORM_NOTICE_HELPERS
export function stripTrailingNonPlatformNotice(raw) {
  const rawScope = String(raw || "").trim();
  if (!rawScope) return "";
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
  return cleaned ? (/[.!?]$/.test(cleaned) ? cleaned : cleaned + ".") : "";
}
// END_NON_PLATFORM_NOTICE_HELPERS

function launchGuide(x, privatePreview) {
  const panel = el("section",null,"launch-guide");
  panel.setAttribute("aria-label","How to run");
  const builtIn = x.namespace==="id";
  const game = builtIn && midway.get(x.id);
  const board = builtIn && boardGames.has(x.id);
  const pad = builtIn && (game || commandPad(x.id));
  const offline = offlineFile(x);
  const presenter = isOfficialPlatformListing(x);
  const cartridgeMachine = isOfficialCartridgeMachineListing(x);
  const fixturePreview = isOfficialFixtureSubsetListing(x);
  const launchUrl = !builtIn ? safeHttpUrl(x.launch) : null;
  if (privatePreview) {
    panel.append(el("strong",approvedHost ? "Private app preview" : "Private Checklist preview","edition"),
      el("p","Open the signed build here while connected. The downloaded file runs separately."));
    return panel;
  }
  const edition = !builtIn ? (launchUrl ? "Publisher website" : "Download only") :
    presenter ? "Browser platform" :
    cartridgeMachine ? "Cartridge machine runtime" :
    fixturePreview ? "Fixture preview" : "Runs in this browser";
  panel.append(el("strong",edition,"edition"));
  if (!builtIn) {
    panel.append(el("p",launchUrl ? "Continue to "+launchUrl.host+" to run this release." :
      "Download and run the package on a compatible device. Checking in only records a session."));
    return panel;
  }
  if ((presenter || cartridgeMachine || fixturePreview) && x.degraded) panel.append(el("p",x.degraded));
  if (cartridgeMachine || fixturePreview) {
    const cleanScope = stripTrailingNonPlatformNotice(x.compatibilityScope);
    if (cleanScope) panel.append(el("p",cleanScope));
    panel.append(el("p","Not an ID app platform (promotion requires #21467 conformance)."));
    if (x.consoleRoute && /^\/try\/system\/[a-z0-9-]+\/$/.test(x.consoleRoute)) {
      const consoleLink = link("Open full "+(x.upstreamName || x.title)+" console →",withTarget(x.consoleRoute));
      consoleLink.className = "action-link";
      panel.append(consoleLink);
    }
  }
  const rows = [];
  if (x.id==="driftline") rows.push(
    ["Play","75 seconds, five hearts. Reach 2,600 points and survive all three currents."],
    ["Controls","Drag to steer or hold arrows, WASD or a gamepad stick. Tap Dash or press Space to dodge."],
    ["Co-op","Invite a second pilot by Iroh or use a Cloudflare room on Launchpad. The offline file is solo."],
  );
  if (x.id==="aurora-reach") rows.push(
    ["Play","Play Wake Rush in real time, try turn-based Last Rescue, or choose Free sail for the public Cloudflare ocean and private Iroh crews."],
    ["Controls","Drag the stick or hold a point on the sea. Use WASD or the arrows and Space to dash."],
    ["First voyage","Tow the castaways home before time runs out. Dash through krakens, grab pearls and pick upgrades."],
  );
  if (x.id==="garden") rows.push(["Play","Online only · changes are shared with other gardeners."]);
  if (board) rows.push(["Controls","Tap the board"+(["chess","checkers","reversi","connect-four"].includes(x.id)
    ? " · computer opponent available" : "")]);
  if (board) rows.push(["First move",boardHints[x.id]]);
  if (builtIn && x.id==="vault") rows.push(["Notes","Follow [[links]], search text or export a note as Markdown."]);
  if (builtIn && x.id==="notebook") rows.push(["Cells","Try price = 12 in one cell and price * 3 in another. Run all gives 36."]);
  if (builtIn && x.id==="checklist") rows.push(["Tasks","Switch lists, edit, reorder and track what’s left."]);
  if (builtIn && x.id==="cloud-cobbler") rows.push(["Campaign","12 skies · 36 stars · undo and retry"]);
  if (pad?.keys.length) rows.push(["Controls","Touch buttons or keyboard"]);
  if (game) rows.push(["Progress","Automatic recovery and three local save slots · A, B and C (cached from Cloudflare)"]);
  else if (portable.has(x.id)) rows.push(["Progress","Automatic recovery · checkpoints, files and private account backups"]);
  else if (offline==="ID-Everyday.html") rows.push(["Progress","Autosaved inputs and comparisons · JSON backup"]);
  else if (offline==="ID-Tables.html") rows.push(["Export","CSV or JSON file"]);
  else if (resumable(x)) rows.push(["Progress","Resume your work in this browser."]);
  if (offline) rows.push(["Offline","Open "+offline+" in a browser after downloading."]);
  if (rows.length) panel.append(facts(rows,"run-options"));
  if (pad) {
    const how = el("details");
    how.append(el("summary",game ? "Keyboard and touch controls" : "Controls"));
    if (!game) how.append(el("p",pad.hint));
    if (game) {
      const keys = el("ul",null,"game-bindings");
      for (const [key,label] of game.keys) {
        const row = el("li");
        row.append(el("kbd",key.toUpperCase()),el("span",label));
        keys.append(row);
      }
      how.append(keys);
    }
    panel.append(how);
  }
  return panel;
}

// Only a trusted, separately provisioned top-level Store can attach
// private offline controls. No catalog response or URL can enable this.
let offlineLibrary, closeOffline;
export function attachOfflineStore(library) {
  if (window !== top || !document.body.hasAttribute("data-private-offline") ||
      offlineLibrary || !(library.signal instanceof AbortSignal) || library.signal.aborted)
    throw Error("private-store-required");
  offlineLibrary = library;
  const detach = () => {
    if (offlineLibrary !== library) return;
    offlineLibrary = undefined;
    closeOffline?.();
    closeOffline = undefined;
  };
  library.signal.addEventListener("abort",detach,{ once:true });
  if (app && data && visible) show();
  return detach;
}

let selectedLeaderboard = null;

const STORE_VERIFICATION_TIER_LABELS = Object.freeze({
  verified_roc: "Verified · Roc",
  verified_replay: "Verified · Replay",
  verified_ram_watch: "Verified · RAM Watch",
  verified_host_abi: "Verified · Host ABI",
  self_reported: "Self-reported",
});

function leaderboardPlayerName(row) {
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
}

function metricSpecFromBoard(boardSpec) {
  const metricKey = boardSpec?.metric || "score";
  const schemaEntry = boardSpec?.metricsSchema?.[metricKey];
  if (schemaEntry && typeof schemaEntry.unit === "string") {
    return schemaEntry;
  }
  if (metricKey === "timeMs" || metricKey === "bestLapMs" || metricKey === "ms") return { unit: "ms" };
  if (metricKey === "completionPct" || metricKey === "pct") return { unit: "pct", precision: 1 };
  if (metricKey === "kda") return { unit: "kda", precision: 2 };
  if (metricKey === "elo") return { unit: "elo" };
  if (metricKey === "winRate" || metricKey === "ratio") return { unit: "ratio" };
  if (metricKey === "moves") return { unit: "moves" };
  if (metricKey === "frames") return { unit: "frames" };
  return { unit: "points" };
}

function formatLeaderboardDetails(row, boardSpec) {
  const parts = [];
  const stats = row?.matchStats && typeof row.matchStats === "object" ? row.matchStats : null;
  const metrics = row?.metrics && typeof row.metrics === "object" ? row.metrics : null;
  const combined = { ...(metrics || {}), ...(stats || {}) };

  if (Number.isFinite(combined.wins) || Number.isFinite(combined.losses)) {
    const w = Number.isFinite(combined.wins) ? combined.wins : 0;
    const l = Number.isFinite(combined.losses) ? combined.losses : 0;
    const d = Number.isFinite(combined.draws) ? combined.draws : 0;
    parts.push(d > 0 ? `${w}W-${l}L-${d}D` : `${w}W-${l}L`);
  }
  if (
    Number.isFinite(combined.kills) &&
    combined.kills >= 0 &&
    Number.isFinite(combined.deaths) &&
    combined.deaths >= 0 &&
    (combined.assists === undefined || (Number.isFinite(combined.assists) && combined.assists >= 0))
  ) {
    const a = Number.isFinite(combined.assists) ? combined.assists : 0;
    const kda = computeKda(combined.kills, combined.deaths, a);
    parts.push(`${combined.kills}/${combined.deaths}/${a} · KDA ${Number.isFinite(kda) ? kda.toFixed(2) : "0.00"}`);
  }
  if (Number.isFinite(combined.elo) && boardSpec?.metric !== "elo") {
    parts.push(`Elo ${Math.round(combined.elo)}`);
  }
  if (Number.isFinite(combined.laps)) {
    parts.push(`Laps ${combined.laps}`);
  }
  if (Number.isFinite(combined.bestLapMs) && combined.bestLapMs >= 1 && combined.bestLapMs <= 86_400_000) {
    parts.push(`Best ${formatMetricValue(combined.bestLapMs, { unit: "ms" })}`);
  }
  const rawSplits = Array.isArray(combined.splitsMs)
    ? combined.splitsMs
    : Array.isArray(metrics?.splitsMs)
      ? metrics.splitsMs
      : Array.isArray(stats?.splitsMs)
        ? stats.splitsMs
        : null;
  if (rawSplits) {
    const splits = rawSplits
      .filter(ms => typeof ms === "number" && Number.isFinite(ms) && ms >= 1 && ms <= 86_400_000)
      .slice(0, 64);
    if (splits.length > 0) {
      parts.push(`Splits ${splits.map(ms => formatMetricValue(ms, { unit: "ms" })).join(" / ")}`);
    }
  }
  if (combined.level !== undefined && combined.level !== null && combined.level !== "") {
    parts.push(`Lv ${combined.level}`);
  } else if (combined.levelReached !== undefined && combined.levelReached !== null && combined.levelReached !== "") {
    parts.push(`Lv ${combined.levelReached}`);
  }
  if (Number.isFinite(combined.completionPct) && combined.completionPct >= 0 && combined.completionPct <= 100) {
    parts.push(`${combined.completionPct}%`);
  }
  if (Number.isFinite(combined.deaths) && !Number.isFinite(combined.kills)) {
    parts.push(`${combined.deaths} deaths`);
  }
  if (Number.isFinite(combined.coins)) {
    parts.push(`${combined.coins} coins`);
  }
  return parts.join(" · ");
}

function renderLeaderboardSection(x, signal) {
  if (
    !x ||
    typeof x.id !== "string" ||
    !x.id.trim() ||
    isPoolExcludedScope(x.id) ||
    isPoolExcludedDiscoveryId(x.id) ||
    x.leaderboardSupport?.excluded === true ||
    isNonAppItem(x)
  ) {
    return null;
  }

  const scope = x.id.trim();
  const section = el("section", null, "leaderboard-panel");
  section.setAttribute("aria-label", "Leaderboard");

  const header = el("div", null, "lb-header");
  header.append(el("h2", "Leaderboard"));
  const dirPill = el("span", "Verified only", "lb-tier-badge");
  header.append(dirPill);
  section.append(header);

  const normalizeBoardSpec = entry => {
    if (typeof entry === "string") {
      if (!isValidBoardId(entry)) return null;
      return (
        getBoardSpec(scope, entry, {
          systemId: x.systemId,
          allowDynamic: true,
          allowCustomBoardId: true,
        }) || {
          boardId: entry,
          label: entry,
          direction: "desc",
          metric: "points",
          category: "score",
        }
      );
    }
    if (entry && typeof entry === "object" && !Array.isArray(entry)) {
      const boardId = typeof entry.boardId === "string" ? entry.boardId : "";
      if (!isValidBoardId(boardId)) return null;
      const explicitDirection =
        entry.direction === "asc" || entry.direction === "desc" ? entry.direction : null;
      const base = getBoardSpec(scope, boardId, {
        systemId: x.systemId,
        allowDynamic: true,
        allowCustomBoardId: true,
        ...(explicitDirection ? { sortDirection: explicitDirection } : {}),
      });
      const direction = explicitDirection || (base?.direction === "asc" ? "asc" : "desc");
      const label =
        typeof entry.label === "string" && entry.label.trim()
          ? entry.label
          : base?.label || boardId;
      const category =
        typeof entry.category === "string" && entry.category.trim()
          ? entry.category
          : base?.category || "score";
      const metric =
        typeof entry.metric === "string" && entry.metric.trim()
          ? entry.metric
          : typeof entry.primaryMetric?.key === "string" && entry.primaryMetric.key.trim()
            ? entry.primaryMetric.key
            : base?.metric || base?.primaryMetric?.key || "points";
      const tiebreakers = Array.isArray(entry.tiebreakers)
        ? entry.tiebreakers
        : base?.tiebreakers;
      const metricsSchema =
        entry.metricsSchema && typeof entry.metricsSchema === "object"
          ? entry.metricsSchema
          : base?.metricsSchema;
      const primaryMetric =
        entry.primaryMetric && typeof entry.primaryMetric === "object"
          ? entry.primaryMetric
          : base?.primaryMetric;
      return {
        ...base,
        ...entry,
        boardId,
        label,
        direction,
        category,
        metric,
        ...(tiebreakers ? { tiebreakers } : {}),
        ...(metricsSchema ? { metricsSchema } : {}),
        ...(primaryMetric ? { primaryMetric } : {}),
      };
    }
    return null;
  };

  const normalizeBoardList = rawBoards => {
    const out = [];
    const seen = new Set();
    if (Array.isArray(rawBoards)) {
      for (const entry of rawBoards) {
        const spec = normalizeBoardSpec(entry);
        if (!spec || seen.has(spec.boardId)) continue;
        seen.add(spec.boardId);
        out.push(spec);
      }
    }
    if (!out.length) {
      for (const spec of listBoardSpecs(scope, { systemId: x.systemId })) {
        const normalized = normalizeBoardSpec(spec);
        if (!normalized || seen.has(normalized.boardId)) continue;
        seen.add(normalized.boardId);
        out.push(normalized);
      }
    }
    if (!out.length) {
      out.push({
        boardId: DEFAULT_BOARD_ID,
        label: "High Score",
        direction: "desc",
        metric: "points",
        category: "score",
      });
    }
    return out;
  };

  const controls = el("div", null, "lb-controls");
  const initialBoards = normalizeBoardList(x.leaderboardSupport?.boards);
  let knownBoards = initialBoards;
  let activeBoardId = initialBoards[0].boardId;
  let activeBoardSpec = initialBoards[0];
  let showSelfReported = false;
  let userToggledSelfReported = false;
  let defaultFallbackActive = false;
  let loadSeq = 0;

  const boardSelect = el("select", null, "lb-board-select");
  boardSelect.setAttribute("aria-label", "Select leaderboard");
  const populateBoardSelect = boards => {
    boardSelect.replaceChildren();
    const list = normalizeBoardList(boards);
    knownBoards = list;
    if (!list.some(b => b.boardId === activeBoardId)) {
      activeBoardId = list[0].boardId;
    }
    for (const b of list) {
      const opt = el("option", `${b.label || b.boardId} (${b.direction === "asc" ? "ASC" : "DESC"})`);
      opt.value = b.boardId;
      if (b.boardId === activeBoardId) opt.selected = true;
      boardSelect.append(opt);
    }
    boardSelect.value = activeBoardId;
    activeBoardSpec = knownBoards.find(b => b.boardId === activeBoardId) || knownBoards[0];
  };
  populateBoardSelect(initialBoards);
  boardSelect.onchange = () => {
    const next = boardSelect.value;
    if (isValidBoardId(next)) {
      activeBoardId = next;
      activeBoardSpec =
        knownBoards.find(b => b.boardId === next) ||
        normalizeBoardSpec(next) ||
        knownBoards[0];
      void loadBoard();
    }
  };
  controls.append(boardSelect);

  const toggleLabel = el("label", null, "lb-optin-toggle");
  const toggleInput = el("input", null, "lb-self-reported-toggle");
  toggleInput.type = "checkbox";
  toggleInput.checked = false;
  toggleInput.onchange = () => {
    userToggledSelfReported = true;
    showSelfReported = Boolean(toggleInput.checked);
    void loadBoard();
  };
  toggleLabel.append(toggleInput, el("span", "Show unverified / self-reported"));
  controls.append(toggleLabel);
  section.append(controls);

  const statusLine = el("p", "Loading leaderboard…", "lb-status");
  statusLine.setAttribute("role", "status");
  section.append(statusLine);

  const bodyMount = el("div", null, "lb-body");
  section.append(bodyMount);

  // Option 4: Collapsible personal-best / self-reported logger for ANY non-Pool app or cartridge.
  const submitDetails = el("details", null, "lb-submit-details");
  submitDetails.append(el("summary", "Log unverified personal best"));
  const submitForm = el("form", null, "lb-submit-form");
  const scoreInput = el("input", null, "lb-input");
  scoreInput.name = "score";
  scoreInput.type = "number";
  scoreInput.step = "any";
  scoreInput.placeholder = "Score / Time (ms) / Level";
  scoreInput.setAttribute("aria-label", "Score or metric value");

  const outcomeSelect = el("select", null, "lb-input");
  outcomeSelect.name = "outcome";
  outcomeSelect.setAttribute("aria-label", "Match outcome");
  for (const [val, lbl] of [["", "No match outcome"], ["win", "Win"], ["loss", "Loss"], ["draw", "Draw"]]) {
    const o = el("option", lbl);
    o.value = val;
    outcomeSelect.append(o);
  }
  const killsInput = el("input", null, "lb-input lb-input-compact");
  killsInput.name = "kills";
  killsInput.type = "number";
  killsInput.min = "0";
  killsInput.placeholder = "K";
  killsInput.setAttribute("aria-label", "Kills");
  const deathsInput = el("input", null, "lb-input lb-input-compact");
  deathsInput.name = "deaths";
  deathsInput.type = "number";
  deathsInput.min = "0";
  deathsInput.placeholder = "D";
  deathsInput.setAttribute("aria-label", "Deaths");
  const assistsInput = el("input", null, "lb-input lb-input-compact");
  assistsInput.name = "assists";
  assistsInput.type = "number";
  assistsInput.min = "0";
  assistsInput.placeholder = "A";
  assistsInput.setAttribute("aria-label", "Assists");

  const opponentEloInput = el("input", null, "lb-input lb-input-compact");
  opponentEloInput.name = "opponentElo";
  opponentEloInput.type = "number";
  opponentEloInput.min = "100";
  opponentEloInput.max = "4000";
  opponentEloInput.step = "1";
  opponentEloInput.placeholder = "Opp Elo";
  opponentEloInput.setAttribute("aria-label", "Opponent Elo");

  const opponentIdInput = el("input", null, "lb-input");
  opponentIdInput.name = "opponentId";
  opponentIdInput.type = "text";
  opponentIdInput.placeholder = "Opponent ID";
  opponentIdInput.setAttribute("aria-label", "Opponent ID");

  const lapsInput = el("input", null, "lb-input lb-input-compact");
  lapsInput.name = "laps";
  lapsInput.type = "number";
  lapsInput.min = "0";
  lapsInput.step = "1";
  lapsInput.placeholder = "Laps";
  lapsInput.setAttribute("aria-label", "Laps");

  const bestLapMsInput = el("input", null, "lb-input");
  bestLapMsInput.name = "bestLapMs";
  bestLapMsInput.type = "number";
  bestLapMsInput.min = "1";
  bestLapMsInput.max = "86400000";
  bestLapMsInput.step = "any";
  bestLapMsInput.placeholder = "Best lap (ms)";
  bestLapMsInput.setAttribute("aria-label", "Best lap time (ms)");

  const splitsMsInput = el("input", null, "lb-input");
  splitsMsInput.name = "splitsMs";
  splitsMsInput.type = "text";
  splitsMsInput.placeholder = "Splits ms (e.g. 13500, 14100)";
  splitsMsInput.setAttribute("aria-label", "Split times (ms, comma-separated)");

  const levelInput = el("input", null, "lb-input lb-input-compact");
  levelInput.name = "level";
  levelInput.type = "number";
  levelInput.min = "0";
  levelInput.step = "1";
  levelInput.placeholder = "Level";
  levelInput.setAttribute("aria-label", "Level");

  const submitBtn = el("button", "Submit unverified entry", "lb-submit-btn");
  submitBtn.type = "submit";
  const submitStatus = el("p", "", "lb-submit-status");
  submitStatus.setAttribute("role", "status");

  submitForm.append(
    scoreInput,
    outcomeSelect,
    killsInput,
    deathsInput,
    assistsInput,
    opponentEloInput,
    opponentIdInput,
    lapsInput,
    bestLapMsInput,
    splitsMsInput,
    levelInput,
    submitBtn,
  );
  submitForm.onsubmit = async ev => {
    ev.preventDefault();
    const rawScoreText = String(scoreInput.value ?? "").trim();
    const numericVal = Number(rawScoreText);
    const isMatchBoard = activeBoardSpec?.category === "match_competitive" && Boolean(outcomeSelect.value);
    if (!isMatchBoard && (rawScoreText === "" || !Number.isFinite(numericVal))) {
      submitStatus.textContent = "Enter a valid numeric score.";
      return;
    }

    const parseOptionalNum = (inputEl, { integer = false, min = -Infinity, max = Infinity, label = "value" } = {}) => {
      const raw = String(inputEl.value ?? "").trim();
      if (raw === "") return { ok: true, value: undefined };
      const num = Number(raw);
      if (!Number.isFinite(num) || (integer && !Number.isInteger(num)) || num < min || num > max) {
        return { ok: false, error: `Enter a valid ${label}.` };
      }
      return { ok: true, value: num };
    };

    const killsParsed = parseOptionalNum(killsInput, { integer: true, min: 0, max: 1_000_000, label: "kills count" });
    if (!killsParsed.ok) {
      submitStatus.textContent = killsParsed.error;
      return;
    }
    const deathsParsed = parseOptionalNum(deathsInput, { integer: true, min: 0, max: 1_000_000, label: "deaths count" });
    if (!deathsParsed.ok) {
      submitStatus.textContent = deathsParsed.error;
      return;
    }
    const assistsParsed = parseOptionalNum(assistsInput, { integer: true, min: 0, max: 1_000_000, label: "assists count" });
    if (!assistsParsed.ok) {
      submitStatus.textContent = assistsParsed.error;
      return;
    }

    let payload;
    if (isMatchBoard) {
      const oppEloParsed = parseOptionalNum(opponentEloInput, { min: 100, max: 4000, label: "opponent Elo (100-4000)" });
      if (!oppEloParsed.ok) {
        submitStatus.textContent = oppEloParsed.error;
        return;
      }
      const opponentId = String(opponentIdInput.value ?? "").trim();
      payload = {
        op: "record_match",
        boardId: activeBoardId,
        outcome: outcomeSelect.value,
        ...(killsParsed.value !== undefined ? { kills: killsParsed.value } : {}),
        ...(deathsParsed.value !== undefined ? { deaths: deathsParsed.value } : {}),
        ...(assistsParsed.value !== undefined ? { assists: assistsParsed.value } : {}),
        ...(oppEloParsed.value !== undefined ? { opponentElo: oppEloParsed.value } : {}),
        ...(opponentId ? { opponentId } : {}),
      };
    } else {
      const lapsParsed = parseOptionalNum(lapsInput, { integer: true, min: 0, max: 1000, label: "laps count" });
      if (!lapsParsed.ok) {
        submitStatus.textContent = lapsParsed.error;
        return;
      }
      const bestLapMsParsed = parseOptionalNum(bestLapMsInput, { min: 1, max: 86_400_000, label: "best lap time (ms)" });
      if (!bestLapMsParsed.ok) {
        submitStatus.textContent = bestLapMsParsed.error;
        return;
      }
      const levelParsed = parseOptionalNum(levelInput, { integer: true, min: 0, max: 10_000, label: "level" });
      if (!levelParsed.ok) {
        submitStatus.textContent = levelParsed.error;
        return;
      }
      const rawSplitsText = String(splitsMsInput.value ?? "").trim();
      let splitsMs;
      if (rawSplitsText !== "") {
        const splitTokens = rawSplitsText.split(",").map(token => token.trim()).filter(Boolean);
        const parsedSplits = splitTokens.map(token => Number(token));
        if (
          !parsedSplits.length ||
          parsedSplits.length > 64 ||
          parsedSplits.some(ms => !Number.isFinite(ms) || ms < 1 || ms > 86_400_000)
        ) {
          submitStatus.textContent = "Enter up to 64 comma-separated split times in ms (1-86400000, e.g. 13500, 14100).";
          return;
        }
        splitsMs = parsedSplits;
      }
      const rawMetric = activeBoardSpec?.metric;
      const normalizedMetric = !rawMetric || rawMetric === "score" ? "points" : rawMetric;
      payload = {
        op: "submit_self_reported",
        boardId: activeBoardId,
        score: numericVal,
        metric: normalizedMetric,
        sortDirection: activeBoardSpec?.direction === "asc" ? "asc" : "desc",
        metrics: {
          ...(killsParsed.value !== undefined ? { kills: killsParsed.value } : {}),
          ...(deathsParsed.value !== undefined ? { deaths: deathsParsed.value } : {}),
          ...(assistsParsed.value !== undefined ? { assists: assistsParsed.value } : {}),
          ...(lapsParsed.value !== undefined ? { laps: lapsParsed.value } : {}),
          ...(bestLapMsParsed.value !== undefined ? { bestLapMs: bestLapMsParsed.value } : {}),
          ...(splitsMs ? { splitsMs } : {}),
          ...(levelParsed.value !== undefined ? { level: levelParsed.value } : {}),
        },
      };
    }
    submitBtn.disabled = true;
    submitStatus.textContent = "Submitting…";
    try {
      const res = await fetch("/try/league/api?scope=" + encodeURIComponent(scope), {
        method: "POST",
        credentials: "same-origin",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(payload),
        signal,
      });
      if (signal?.aborted) return;
      const body = await res.json().catch(() => ({}));
      if (!res.ok || body.ok === false) {
        submitStatus.textContent = body.error || `Submit failed (HTTP ${res.status}).`;
      } else {
        submitStatus.textContent = "Recorded unverified entry.";
        scoreInput.value = "";
        lapsInput.value = "";
        bestLapMsInput.value = "";
        splitsMsInput.value = "";
        opponentEloInput.value = "";
        opponentIdInput.value = "";
        levelInput.value = "";
        if (showSelfReported) void loadBoard();
      }
    } catch (err) {
      if (!signal?.aborted) {
        submitStatus.textContent = err instanceof Error ? err.message : "Submit failed.";
      }
    } finally {
      submitBtn.disabled = false;
    }
  };
  submitDetails.append(submitForm, submitStatus);
  section.append(submitDetails);

  const renderRowsTable = (rows, boardSpec, isSelfTable = false) => {
    const metricSpec = metricSpecFromBoard(boardSpec);
    const table = el("table", null, "lb-table");
    const thead = el("thead");
    const headRow = el("tr");
    for (const col of ["#", "Player", boardSpec?.label || "Score", "Details", "Tier"]) {
      headRow.append(el("th", col));
    }
    thead.append(headRow);
    table.append(thead);

    const tbody = el("tbody");
    rows.forEach((row, idx) => {
      const tr = el("tr");
      tr.append(el("td", String(row.rank ?? idx + 1)));
      tr.append(el("td", leaderboardPlayerName(row)));
      tr.append(el("td", formatMetricValue(row.score, metricSpec)));
      tr.append(el("td", formatLeaderboardDetails(row, boardSpec) || "—"));
      const tierTd = el("td");
      const tierKey = isSelfTable
        ? "self_reported"
        : normalizeVerificationTier(row.verificationTier, row.trust);
      const badge = el(
        "span",
        STORE_VERIFICATION_TIER_LABELS[tierKey] || tierKey,
        "lb-tier-badge" + (tierKey === "self_reported" ? " is-self-reported" : ""),
      );
      tierTd.append(badge);
      if (typeof row.runId === "string" && /^[A-Za-z0-9_-]{8,128}$/.test(row.runId)) {
        const replayLink = link("Replay", `/try/runs/${encodeURIComponent(row.runId)}?format=html`);
        replayLink.className = "lb-replay-link";
        tierTd.append(el("span", " "), replayLink);
      }
      tr.append(tierTd);
      tbody.append(tr);
    });
    table.append(tbody);
    return table;
  };

  const loadBoard = async () => {
    if (signal?.aborted) return;
    const seq = ++loadSeq;
    dirPill.textContent = defaultFallbackActive
      ? "Self-reported fallback (no RAM-watch / native scorer)"
      : showSelfReported
        ? "Verified + Self-reported"
        : "Verified only";
    dirPill.className = defaultFallbackActive ? "lb-tier-badge is-self-reported" : "lb-tier-badge";
    statusLine.textContent = "Loading leaderboard…";

    const params = new URLSearchParams();
    params.set("scope", scope);
    params.set("boardId", activeBoardId);
    params.set("trust", "verified_tier");
    params.set("limit", "25");
    if (userToggledSelfReported) {
      params.set("includeSelfReported", showSelfReported ? "1" : "0");
    }

    try {
      const res = await fetch("/try/league/api?" + params.toString(), {
        cache: "no-store",
        signal,
      });
      if (signal?.aborted || seq !== loadSeq) return;
      if (!res.ok) {
        bodyMount.replaceChildren();
        statusLine.textContent = `Leaderboard unavailable (HTTP ${res.status}).`;
        return;
      }
      const body = await res.json();
      if (signal?.aborted || seq !== loadSeq) return;

      const autoFallback = body?.defaultIncludeSelfReported === true;
      if (!userToggledSelfReported) {
        showSelfReported = autoFallback;
        toggleInput.checked = autoFallback;
        defaultFallbackActive = autoFallback;
      } else {
        defaultFallbackActive = autoFallback && showSelfReported;
      }
      if (defaultFallbackActive) {
        dirPill.textContent = "Self-reported fallback (no RAM-watch / native scorer)";
        dirPill.className = "lb-tier-badge is-self-reported";
      } else {
        dirPill.textContent = showSelfReported ? "Verified + Self-reported" : "Verified only";
        dirPill.className = "lb-tier-badge";
      }

      const serverBoardRaw =
        body.boardSpec && typeof body.boardSpec === "object"
          ? body.boardSpec
          : body.board && typeof body.board === "object"
            ? body.board
            : null;
      const normalizedServerBoard = serverBoardRaw ? normalizeBoardSpec(serverBoardRaw) : null;
      if (Array.isArray(body.boards) && body.boards.length) {
        populateBoardSelect(body.boards);
      }
      if (normalizedServerBoard) {
        activeBoardId = normalizedServerBoard.boardId;
        if (!knownBoards.some(b => b.boardId === activeBoardId)) {
          populateBoardSelect([...knownBoards, normalizedServerBoard]);
        } else {
          boardSelect.value = activeBoardId;
          for (const opt of boardSelect.options) {
            opt.selected = opt.value === activeBoardId;
          }
        }
        activeBoardSpec = normalizedServerBoard;
      } else {
        activeBoardSpec =
          knownBoards.find(b => b.boardId === activeBoardId) ||
          normalizeBoardSpec(activeBoardId) ||
          knownBoards[0];
      }

      const STORE_VERIFIED_PROVENANCE = new Set([
        "verified", "audited", "verified_tier",
        "verified_roc", "verified_replay", "verified_ram_watch", "verified_host_abi",
      ]);
      const normProvTok = v => typeof v === "string" ? v.trim().toLowerCase().replace(/[\s-]+/g, "_") : "";
      const isStrictVerifiedRow = r => {
        if (!r || typeof r !== "object") return false;
        const tier = normalizeVerificationTier(r.verificationTier, r.trust);
        if (!isVerifiedTier(tier)) return false;
        for (const raw of [r.verificationTier, r.trust, r.tier]) {
          if (raw !== undefined && raw !== null && raw !== "") {
            const tok = normProvTok(raw);
            if (!tok || !STORE_VERIFIED_PROVENANCE.has(tok)) return false;
          }
        }
        return true;
      };

      const rawRows = Array.isArray(body.rows) ? body.rows : [];
      const verifiedRows = rawRows.filter(isStrictVerifiedRow);

      const selfRows = [];
      if (showSelfReported) {
        const seen = new Set();
        const pushSelf = r => {
          if (!r || typeof r !== "object") return;
          const key = `${r.playerId || r.displayName || r.player || ""}:${r.score}:${r.runId || ""}`;
          if (seen.has(key)) return;
          seen.add(key);
          selfRows.push(r);
        };
        if (Array.isArray(body.selfReportedRows)) {
          for (const r of body.selfReportedRows) pushSelf(r);
        }
        if (Array.isArray(body.entries)) {
          for (const r of body.entries) {
            const tier = normalizeVerificationTier(r?.verificationTier, r?.trust);
            if (tier === "self_reported" || normProvTok(r?.trust) === "self_reported") pushSelf(r);
          }
        }
        for (const r of rawRows) {
          const tier = normalizeVerificationTier(r?.verificationTier, r?.trust);
          if (tier === "self_reported" || normProvTok(r?.trust) === "self_reported") pushSelf(r);
        }
      }

      bodyMount.replaceChildren();
      statusLine.textContent = verifiedRows.length
        ? `${verifiedRows.length} verified ${verifiedRows.length === 1 ? "entry" : "entries"}${activeBoardSpec?.direction === "asc" ? " · lower is better" : ""}`
        : defaultFallbackActive
          ? "No verified scores on this board yet · showing self-reported fallback."
          : "No verified scores on this board yet.";

      if (verifiedRows.length) {
        bodyMount.append(renderRowsTable(verifiedRows, activeBoardSpec, false));
      } else if (!showSelfReported) {
        bodyMount.append(
          el("p", "Unverified / self-reported entries are hidden by default. Enable the toggle above to view them.", "lb-empty"),
        );
      }

      if (showSelfReported) {
        const selfWrap = el("div", null, "lb-self-reported-section");
        selfWrap.append(el("h3", "Unverified / Self-reported"));
        if (defaultFallbackActive) {
          selfWrap.append(
            el(
              "span",
              "Self-reported fallback (no RAM-watch / native scorer)",
              "lb-tier-badge is-self-reported lb-fallback-badge",
            ),
          );
        }
        if (selfRows.length) {
          selfWrap.append(renderRowsTable(selfRows, activeBoardSpec, true));
        } else {
          selfWrap.append(el("p", "No self-reported entries yet.", "lb-empty"));
        }
        bodyMount.append(selfWrap);
      }
    } catch (err) {
      if (signal?.aborted || seq !== loadSeq) return;
      bodyMount.replaceChildren();
      statusLine.textContent = err instanceof Error ? err.message : "Could not load leaderboard.";
    }
  };

  void loadBoard();
  return section;
}

export { formatLeaderboardDetails, renderLeaderboardSection };

function show() {
  closeOffline?.();
  closeOffline = undefined;
  const x = selected(), root = $("#detail");
  for (const b of $("#cards").children) {
    const current = b.dataset.id === x?.id;
    b.setAttribute("aria-current",String(current));
    b.tabIndex = current ? 0 : -1;
  }
  selectedRelease?.abort();
  selectedRelease = undefined;
  selectedLeaderboard?.abort();
  selectedLeaderboard = null;
  root.replaceChildren();
  if (!x) {
    let message = "No releases match these filters.";
    if (tab === "saved" && !data.listings.some(onShelf)) {
      message = shelf === "device" ? "Apps and games with locally cached saves will appear here." :
        shelf === "following" ? "Choose Follow publisher on a listing to see their releases here." :
        shelf === "published" ? "Choose Publish to share your first release." :
        shelf === "updates" ? "No saved releases have changed." : "Choose + Library on any release to save it here.";
    }
    root.append(el("p",message,"empty"));
    if ($("#search").value || $("#platform").value || activeMood || activeGenre || activeTopic || activeTag || activeMechanic) {
      root.append(button("Clear filters",()=>{
        activeMood = "";
        activeGenre = "";
        activeTopic = "";
        activeTag = "";
        activeMechanic = "";
        if ($("#directory-genre")) $("#directory-genre").value = "";
        if ($("#directory-topic")) $("#directory-topic").value = "";
        if ($("#directory-tag")) $("#directory-tag").value = "";
        $("#search").value = $("#platform").value = "";
        syncTaxonomyUrl();
        browse();
        $("#search").focus();
      },"clear-filters"));
    }
    return;
  }
  const url = new URL(location.href);
  url.search = new URLSearchParams({id:x.id});
  if (publisher) url.searchParams.set("publisher",publisher);
  if (activeGenre) url.searchParams.set("genre",activeGenre);
  if (activeTopic) url.searchParams.set("topic",activeTopic);
  if (activeTag) url.searchParams.set("tag",activeTag);
  if (activeMechanic) url.searchParams.set("mechanic",activeMechanic);
  if (community) url.searchParams.set("community","1");
  if (!directory.open && !$("#modal").open) history.replaceState(null,"",roomLink(url.href,x.id));
  const title = el("h1",String(x.title ?? ""));
  title.id = "title";
  const body = el("div",null,"body");
  const builtIn = x.namespace === "id";
  const compact = builtIn && !isGame(x) && !x.image && x.id !== "flight";
  const named = builtIn && (x.id === "irc" || x.id === "forums");
  const roomPicker = named && !x.hidden && x.launch && canShare();
  const meta = el("div",null,"tags");
  if (x.hidden) meta.append(el("b","Hidden by admin"));
  if (featuredListing(x)) meta.append(el("b","★ Featured"));
  if (isVerifiedListing(x)) {
    const badge = el("b","✓ Verified","verified-badge");
    badge.title = "Verified in Store census";
    meta.append(badge);
  }
  meta.append(el("span",builtIn ? category(x) : x.kind));
  meta.append(el("span",resolveListingProvenance(x).license,"license-badge"));
  if (compact) {
    const heading = el("div",null,"app-heading");
    heading.append(artwork(x,true),meta,title);
    body.append(heading);
  } else body.append(meta,title);
  if (!builtIn) {
    meta.append(el("span",x.version));
    const path = el("small",null,"path");
    path.append(publisherName(x.namespace,true)," / "+x.name);
    body.append(path);
  }
  body.append(el("p",x.description,"desc"));
  const displayGenres = [...new Set([...(typeof x.primaryGenre === "string" && x.primaryGenre ? [x.primaryGenre] : []), ...asArray(x.genres)].filter(g => isValidGenreFilterSlug(g)))];
  const displayTopics = [...new Set(asArray(x.topics).filter(t => isValidTaxonomySlug(t)))];
  const displayTags = [...new Set(asArray(x.tags).filter(t => isValidTaxonomySlug(t)))];
  const displayMechanics = [...new Set(asArray(x.mechanics).filter(m => isValidTaxonomySlug(m)))];
  if (displayGenres.length || displayTopics.length || displayTags.length || displayMechanics.length || x.playStyle || x.hasReplayOverlay || x.graphIntegrated || x.hasProgression) {
    const chips = el("div",null,"meta-chips");
    if (x.qualityTier === "featured") chips.append(el("span","Featured","meta-chip warm"));
    if (x.hasReplayOverlay) chips.append(el("span","Replay Overlay","meta-chip accent"));
    if (x.graphIntegrated) chips.append(el("span","ID Graph","meta-chip accent"));
    if (x.hasProgression) chips.append(el("span","Progression","meta-chip"));
    if (x.playStyle && x.playStyle !== "tool") chips.append(el("span",x.playStyle,"meta-chip"));
    if (x.players && x.players !== "1") chips.append(el("span",x.players+"p","meta-chip"));
    for (const g of displayGenres) {
      const chip = button(genreDisplayLabel(g), () => filterByGenre(g), "", "meta-chip genre-chip");
      chip.dataset.genre = g;
      chip.setAttribute("aria-label", "Filter by genre: " + genreDisplayLabel(g));
      chip.setAttribute("aria-pressed", String(activeGenre === g));
      chips.append(chip);
    }
    for (const t of displayTopics) {
      const chip = button(taxonomyDisplayLabel(t), () => filterByTopic(t), "", "meta-chip topic-chip");
      chip.dataset.topic = t;
      chip.setAttribute("aria-label", "Filter by topic: " + taxonomyDisplayLabel(t));
      chip.setAttribute("aria-pressed", String(activeTopic === t));
      chips.append(chip);
    }
    for (const m of displayMechanics) {
      const chip = button(taxonomyDisplayLabel(m), () => filterByMechanic(m), "", "meta-chip mechanic-chip");
      chip.dataset.mechanic = m;
      chip.setAttribute("aria-label", "Filter by mechanic: " + taxonomyDisplayLabel(m));
      chip.setAttribute("aria-pressed", String(activeMechanic === m));
      chips.append(chip);
    }
    for (const t of displayTags) {
      const chip = button("#" + t, () => filterByTag(t), "", "meta-chip tag-chip");
      chip.dataset.tag = t;
      chip.setAttribute("aria-label", "Filter by tag: " + taxonomyDisplayLabel(t));
      chip.setAttribute("aria-pressed", String(activeTag === t));
      chips.append(chip);
    }
    body.append(chips);
  }
  const specs = el("details",null,"specs");
  const info = el("div",null,"spec-grid");
  const tools = el("div",null,"actions");
  specs.append(el("summary","Package & compatibility"),info);
  if (builtIn) info.append(el("strong","Version "+x.version),tools);
  const actions = el("div",null,"actions");
  const shard = el("input");
  shard.type = "number"; shard.min = shard.value = "1"; shard.max = String(x.shards);
  if (x.shards > 1) {
    const label = el("label","Shard of "+x.shards);
    label.append(shard);
    actions.append(label);
  }
  const validLaunch = builtIn
    ? safeLocalLaunch(x.launch)
    : (safeHttpUrl(x.launch)?.href || "");
  if (validLaunch && !x.hidden && !roomPicker) actions.append(button(
    builtIn ? openLabel(x)+" "+x.title : "Open hosted app ↗",()=>launch(x,shard.valueAsNumber),"launch","primary"));
  if (!x.hidden && offlineFile(x)==="ID-Midway.html") {
    const collection = el("a","↓ Offline collection","game-download offline-file");
    collection.href = "/try/midway.download";
    collection.download = "ID-Midway.html";
    collection.addEventListener("click", event => {
      if (typeof window.idNativeDownload?.downloadUrl !== "function") return;
      event.preventDefault();
      tryNativeDownload({ url: collection.href, filename: collection.download, mime: "text/html" }).then(handled => {
        if (!handled) location.assign(collection.href);
      });
    });
    actions.append(collection);
  }
  const privatePreview = privateRelease(x);
  const fileLabel = offlineFile(x)===x.filename ? "↓ Offline HTML" :
    x.namespace==="id" && x.filename?.endsWith(".wasm") ? "↓ WASM module" : "↓ Download";
  if (x.filename && !x.hidden) {
    const downloads = builtIn && validLaunch && x.filename.endsWith(".wasm") ? tools : actions;
    downloads.append(button(fileLabel,()=>download(x),"download",validLaunch || privatePreview ? "" : "primary"));
  }
  if (!builtIn && !validLaunch && !data.actor.guest && !x.hidden) actions.append(button("Check in",()=>launch(x,shard.valueAsNumber),"launch"));
  if (!x.hidden) {
    const keep = !saved.has(x.id);
    const save = button(keep ? "+ Library" : "✓ Saved",()=>bookmark(x,keep),"bookmark");
    save.setAttribute("aria-pressed",String(!keep));
    save.title = keep ? (data.actor.guest ? "Save to your device library" : "Save to your ID") : "Remove from your library";
    actions.append(save);
    if (!data.actor.guest && !keep && !pins.has(x.id))
      actions.append(button("Sync this save",()=>bookmark(x,true),"sync-save"));
    if (updated(x)) {
      body.append(el("p","Updated since you saved version "+pins.get(x.id).version+". Review the current release before downloading.","update"));
      actions.append(button("Mark reviewed",()=>bookmark(x,true),"review"));
    }
    const superUrl = superDeepLink(x);
    if (superUrl) {
      const visit = link("Visit in Super", superUrl);
      visit.id = "visit-super";
      visit.className = "action-link super-link";
      actions.append(visit);
    }
    const lbAll = link("Leaderboards", "/try/leaderboards/#app=" + encodeURIComponent(x.id));
    lbAll.id = "all-leaderboards-link";
    lbAll.className = "action-link leaderboards-link";
    actions.append(lbAll);
    const hasReplay = isReplayCapable(x, sessionRows(x).some(r => r.tags.includes("replay")));
    if (hasReplay) {
      const watch = link("Watch all runs", replayOverlayURL(x, true));
      watch.id = "watch-all-runs";
      watch.className = "action-link replay-link";
      actions.append(watch);
    }
    if (!REPLAY_EXCLUDED_IDS.has(String(x.id || "").trim().toLowerCase()) && !isPoolExcludedDiscoveryId(x.id)) {
      actions.append(button("+ Collection", () => addItemToActiveCollection(x.id), "add-collection"));
    }
  }
  body.append(actions);
  if (x.namespace === "id" && !isNonAppItem(x)) {
    const appId = String(x.id || "").trim();
    const declaredPlatforms = new Set(
      asArray(x.platforms)
        .filter(p => typeof p === "string")
        .map(p => p.trim().toLowerCase()),
    );
    const editions = [];
    if (declaredPlatforms.has("roc-stdio") || declaredPlatforms.has("stdio") || declaredPlatforms.has("terminal")) {
      editions.push({ label: "Terminal", href: "/try/platforms/?id=roc-stdio", cmd: `pkgs/id/apps/${appId}/stdio/${appId}-stdio` });
    }
    if (declaredPlatforms.has("roc-ssh") || declaredPlatforms.has("ssh")) {
      editions.push({ label: "SSH", href: "/try/platforms/?id=roc-ssh", cmd: "cargo run -p id-cli -- serve --world --world-ssh-port 2222" });
    }
    if (declaredPlatforms.has("roc-telnet") || declaredPlatforms.has("telnet")) {
      editions.push({ label: "Telnet", href: "/try/platforms/?id=roc-telnet", cmd: "cargo run -p id-cli -- serve --telnet-port 2323" });
    }
    if (declaredPlatforms.has("roc-gemini") || declaredPlatforms.has("gemini")) {
      editions.push({ label: "Gemini", href: "/try/platforms/?id=roc-gemini", cmd: `gemini://localhost/apps/${appId}` });
    }
    if (declaredPlatforms.has("roc-gopher") || declaredPlatforms.has("gopher")) {
      editions.push({ label: "Gopher", href: "/try/platforms/?id=roc-gopher", cmd: `gopher://localhost/1/apps/${appId}` });
    }
    if (
      declaredPlatforms.has("bevy") ||
      declaredPlatforms.has("roc-bevy") ||
      declaredPlatforms.has("id-bevy-presenter") ||
      declaredPlatforms.has("id-native-shell") ||
      declaredPlatforms.has("desktop")
    ) {
      editions.push({ label: "Native / Bevy Desktop", href: "/try/platforms/?id=id-native-shell", cmd: "cargo run -p id-native-shell" });
    }
    if (
      declaredPlatforms.has("android") ||
      declaredPlatforms.has("android-launchpad") ||
      declaredPlatforms.has("roc-web-wasm") ||
      declaredPlatforms.has("web-wasm") ||
      declaredPlatforms.size === 0
    ) {
      editions.push({ label: "Android Launchpad", href: "/try/platforms/?id=android-launchpad", cmd: `https://developing.today/try/store/?id=${encodeURIComponent(appId)}` });
    }
    if (editions.length > 0) {
      const nonWeb = el("section", null, "non-web-editions");
      nonWeb.setAttribute("aria-label", "Non-web platform editions");
      nonWeb.append(el("h2", "Access on other platforms"));
      const list = el("ul", null, "platform-editions-list");
      for (const ed of editions) {
        const li = el("li");
        li.append(link(ed.label, ed.href), el("code", ed.cmd));
        list.append(li);
      }
      nonWeb.append(list);
      body.append(nonWeb);
    }
  }
  if (privatePreview) {
    selectedRelease = new AbortController();
    const preview = el("div");
    body.append(preview);
    releaseStage.listing(preview,selectedRelease.signal);
  }
  const usageStrip = el("section", null, "usage-stats");
  usageStrip.setAttribute("aria-label", "Usage statistics");
  usageStrip.append(facts(statRows(x), "stats"), el("small", STATS_FOOTNOTE, "stats-note"));
  body.append(usageStrip);
  selectedLeaderboard = new AbortController();
  const lbSection = renderLeaderboardSection(x, selectedLeaderboard.signal);
  if (lbSection) body.append(lbSection);
  body.append(renderSourceAndLicenseSection(x));
  const review = modeGuide(x);
  if (review) body.append(review);
  const guide = el("details",null,"game-guide");
  if (isGame(x)) {
    guide.hidden = true;
    body.append(guide);
  }
  if (x.namespace !== "id") {
    body.append(el("small","Publisher upload · Check the file before running it." +
      (data.actor.guest && !validLaunch ? " Sign in to check in." : "")));
  }
  const videoUrl = typeof x.video === "string" && isSafeResultUrl(x.video) ? x.video.trim() : "";
  if (videoUrl && !x.hidden) body.append(link("Watch video ↗",videoUrl));
  const names = el("div",null,"tags");
  names.append(link("Publisher link","?"+new URLSearchParams({namespace:x.namespace,name:x.name})));
  for (const name of aliases(x)) {
    if (builtIn && ["irc","forums","vault","checklist"].includes(x.id) && name === x.id && name !== String(x.title ?? "").toLowerCase()) continue;
    names.append(link("Default · "+name,"?"+new URLSearchParams({alias:name})));
  }
  for (const a of names.querySelectorAll("a")) a.href = roomLink(a.href,x.id);
  if (!x.hidden && !publisher) {
    const count = entries().filter(row=>row.namespace === x.namespace).length;
    (builtIn ? tools : actions).append(button("View publisher · "+count,()=>filterPublisher(x.namespace),"view-publisher"));
  }
  if (!x.hidden && !data.actor.guest) {
    const following = data.following.includes(x.namespace);
    const follow = button(following ? "Unfollow publisher" : "Follow publisher",()=>curate({
      op:"follow",owner:data.actor.id,id:x.id,namespace:x.namespace,following:!following,
    }),"follow");
    follow.setAttribute("aria-pressed",String(following));
    (builtIn ? tools : actions).append(follow);
  }
  const room = rooms.get(x.id);
  const social = el("div",null,"social");
  if (!x.hidden && canShare() && (room == null || validRoom.test(room))) {
    social.append(shareTools(room == null ? {id:x.id} : {id:x.id,room},x.title,named ? "room" : "listing"));
    if (!named) {
      // Reuse the public room visible inside the bundled Roc player.
      // Non-player listings have a stable room per listing, including uploads.
      const channel = x.namespace === "id" && x.launch?.startsWith("/try/player/?app=") ? x.id : "app-"+x.id;
      if (validRoom.test(channel)) social.append(discussion(channel));
    }
  }
  if (roomPicker) {
    const fallback = x.id === "irc" ? "chat" : "forum";
    const form = el("form",null,"room");
    const input = el("input");
    input.id = "room";
    input.value = rooms.get(x.id) ?? fallback;
    input.placeholder = fallback;
    input.pattern = "[a-z0-9][a-z0-9_\\-]{0,47}";
    input.required = true;
    input.autocapitalize = "none";
    input.title = "Use 1–48 lowercase letters, digits, hyphens or underscores. Start with a letter or digit.";
    const label = el("label","Public room");
    label.htmlFor = input.id;
    let edited = false;
    const join = button("Open "+x.title,async ()=>{
      // A malformed incoming link must reach the player's safe fallback
      // unchanged. Validate an edited room before changing the destination.
      if (edited) {
        if (!form.reportValidity()) return;
        rooms.set(x.id,input.value);
        show();
      }
      await launch(x,1);
    },"launch","primary");
    join.type = "button";
    const recent = link("Room activity ↗","#");
    const updateRecent = ()=>{
      recent.hidden = !validRoom.test(input.value);
      if (recent.hidden) recent.removeAttribute("href");
      else recent.href = "/try/store/#activity/room/"+input.value;
    };
    updateRecent();
    form.append(label,input,join,recent);
    if (data.actor.guest) form.append(el("small","Anyone can read public rooms. Sign in to post."));
    form.onsubmit = e=>{
      e.preventDefault();
      join.click();
    };
    input.oninput = ()=>{
      edited = true;
      updateRecent();
      names.hidden = social.hidden = true;
    };
    body.insertBefore(form,actions);
  }
  if (!x.hidden && !named) body.append(launchGuide(x,privatePreview));
  body.append(social);
  info.append(names);
  info.append(el("h2","Compatibility"));
  const rawPlatforms = asArray(x.platforms).filter(name => typeof name === "string");
  const declared = x.namespace==="id" ? rawPlatforms.filter(name=>!["Web","roc-web-wasm"].includes(name)) : rawPlatforms;
  if (declared.length) {
    const list = el("div",null,"tags runtimes");
    for (const name of declared) {
      const label = x.namespace==="id" && Object.hasOwn(otherHosts,name) ? otherHosts[name] : name;
      const span = el("span",label);
      if (x.namespace==="id" && Object.hasOwn(otherHosts,name)) span.dataset.platformId = name;
      list.append(span);
    }
    const caption = x.namespace!=="id" ? "Platforms listed by the publisher" :
      isOfficialPlatformListing(x) ? "Platform target" : "Additional targets listed by the app. The web edition opens here.";
    info.append(el("p",caption),list);
  } else if (x.namespace==="id" && x.machineTarget) {
    const list = el("div",null,"tags runtimes");
    list.append(el("span",x.machineTarget));
    const caption = isOfficialCartridgeMachineListing(x) ? "Cartridge machine target" : "Fixture preview target";
    info.append(el("p",caption),list);
  }
  const reqList = asArray(x.required).filter(k => typeof k === "string");
  const optList = asArray(x.optional).filter(k => typeof k === "string");
  const compatRows = [
    ["Required",reqList.join(", ") || "None listed"],["Optional",optList.join(", ") || "None listed"],
    ["Minimum client FPS",x.minFps],["Recommended FPS",x.recommendedFps],
  ];
  if (isOfficialCartridgeMachineListing(x) || isOfficialFixtureSubsetListing(x)) {
    compatRows.unshift(
      ["Classification",isOfficialCartridgeMachineListing(x) ? "Cartridge machine runtime" : "Fixture / SDK preview"],
      ["ID app platform","No (requires #21467 conformance)"],
    );
    if (x.compatibilityScope) compatRows.push(["Compatibility scope",x.compatibilityScope]);
  }
  info.append(facts(compatRows));
  const features = new Map([
    ["webassembly",typeof WebAssembly === "object"],["webgpu",!!navigator.gpu],
    ["canvas",!!document.createElement("canvas").getContext("2d")],
    ["audio",!!window.AudioContext],["webgl2",typeof WebGL2RenderingContext !== "undefined"],
    ["local storage",storageAvailable()],
  ]);
  for (const [needs,reason] of [[reqList,"Missing requirement"],[optList,"Reduced functionality"]]) {
    const missing = needs.filter(k=>features.get(k.toLowerCase()) === false);
    if (missing.length) body.append(el("p",reason+" · "+missing.join(", "),"warning"));
  }
  if (x.degraded && !(isOfficialPlatformListing(x) || isOfficialCartridgeMachineListing(x) || isOfficialFixtureSubsetListing(x))) body.append(el("p",x.degraded));
  info.append(el("h2","Session profile"),facts([
    ["Intended for",x.audience],["Target users",x.capacity],["Catalog topology",x.topology],["Shards",x.shards],
    ["Server ticks/s",x.tickRate],["Target server FPS",x.serverFps],
  ]));
  if (x.shards > 1) info.append(el("p","Active by shard · "+(Object.entries(x.activeByShard && typeof x.activeByShard === "object" ? x.activeByShard : {}).map(([n,k])=>"#"+n+" ("+k+")").join(", ") || "None active")));
  if (x.sha256) info.append(el("small",x.filename+" · "+Number(x.size).toLocaleString()+" bytes · SHA-256 "+x.sha256,"path"));
  body.append(specs);
  for (const page of asArray(x.pages)) {
    if (page && typeof page === "object" && typeof page.title === "string" && typeof page.markdown === "string") {
      body.append(markdown(page));
    }
  }
  if (data.namespaces.includes(x.namespace)) body.append(button("Publish new version",()=>publish(x)));
  if (data.actor.admin) (builtIn ? info : body).append(curation(x));
  const privateCopy = offlineLibrary && !community && !data.actor.guest &&
    offlineLibrary.owner === data.actor.id && !x.hidden && x.sha256 ? el("div") : null;
  if (privateCopy) actions.after(privateCopy);
  if (compact) root.append(body);
  else {
    const poster = artwork(x);
    root.append(poster,body);
    if (isGame(x)) showScreens(x,poster,meta,guide);
  }
  if (privateCopy) {
    try {
      closeOffline = offlineLibrary.listing(privateCopy,{ id:x.id, sha256:x.sha256, version:x.version });
    } catch { privateCopy.remove(); }
  }
}

let updates, refreshing = 0;
// The selected host supplies the window. Keep community curation on its
// own binding throughout paging, refreshing and publication.
let windowQuery = {}, windowBack = [], windowStatus;
function installCatalogWindow() {
  if (!data.window) return;
  const bar = el("section", null, "catalog-window");
  bar.setAttribute("aria-label","Server catalog");
  const controls = el("form");
  const words = el("input");
  words.type = "search";
  words.placeholder = "Up to six exact words";
  words.maxLength = 128;
  words.setAttribute("aria-label","Search all published listings");
  const field = (label, choices) => {
    const input = el("input"), options = el("datalist");
    input.placeholder = label;
    input.setAttribute("aria-label",label);
    input.maxLength = 64;
    input.pattern = "[a-z0-9][a-z0-9\\-]{0,63}";
    options.id = "catalog-" + label.toLowerCase();
    input.setAttribute("list",options.id);
    for (const value of choices) options.append(new Option(value,value));
    controls.append(input,options);
    return input;
  };
  controls.append(words);
  const genre = field("Genre",GENRE_CATALOG);
  const categories = new Set(data.listings.map(x=>x.category));
  categories.add("community");
  const category = field("Category",[...categories].sort());
  const search = el("button","Search server");
  search.type = "submit";
  controls.append(search);
  const back = button("Previous page",()=>visitWindow(windowBack.at(-1),windowBack.slice(0,-1)));
  const next = button("Next page",()=>visitWindow(
    { ...windowQuery, cursor:data.window.nextCursor },[...windowBack,windowQuery].slice(-64)));
  const reset = button("Catalog home",()=>{
    words.value = genre.value = category.value = "";
    return visitWindow({});
  });
  controls.append(back,next,reset);
  if (!data.actor.guest) controls.append(button("My bookmarks",()=>visitWindow({mode:"saved"})),
    button("My publications",()=>visitWindow({mode:"publisher",publisher:data.actor.id})));
  if (data.actor.admin) controls.append(button("Moderate releases",()=>visitWindow({mode:"moderate"})));
  controls.onsubmit = event => {
    event.preventDefault();
    visitWindow({q:words.value.trim(),category:category.value,genre:genre.value}).catch(report);
  };
  const status = el("small");
  status.role = "status";
  bar.append(controls,status);
  $(".tools").before(bar);
  $("#search").placeholder = "Filter this page or enter id:";
  $("#search").setAttribute("aria-label","Filter current catalog page");
  $("#directory-title").textContent = "Apps on this page";
  windowStatus = () => {
    const { counts, mode, nextCursor } = data.window;
    back.hidden = !windowBack.length;
    next.hidden = !nextCursor;
    if (counts) {
      const { apps, versions, variants } = counts.atLeast;
      const query = Object.entries(counts.query).filter(([,v])=>v).map(([k,v])=>k+"="+v).join(", ");
      status.textContent = "This server · " + (query || "all published listings") + " · at least " +
        apps + " published apps, " + versions + " versions, " + variants + " variants as of " +
        counts.observedAt + ". Filters and library tabs below apply to this page.";
    } else {
      status.textContent = (mode === "moderate" ? "Admin view including hidden releases." : "Your visible bookmarks.") +
        " Filters below apply to this page.";
    }
    if (!data.listings.length && nextCursor) status.textContent += " No matches here. Continue to the next page.";
  };
  windowStatus();
}

async function visitWindow(query, history = []) {
  if (!data.window || !query) return;
  await refresh(null,query,()=>{
    windowBack = history;
    publisher = query.publisher || "";
    tab = "all";
    activeMood = activeGenre = activeTopic = activeTag = activeMechanic = "";
    $("#search").value = $("#platform").value = "";
    for (const selector of ["#directory-genre","#directory-topic","#directory-tag"]) {
      if ($(selector)) $(selector).value = "";
    }
    syncTaxonomyUrl();
  });
}

async function refresh(id = app.snapshot(), query = windowQuery, onApply) {
  updates?.defer();
  const request = ++generation;
  refreshing++;
  let latest;
  try { latest = await api(undefined,undefined,query); }
  finally { refreshing--; }
  if (generation !== request) return;
  if (latest.actor.id !== data.actor.id || latest.actor.admin !== data.actor.admin) {
    location.reload();
    return;
  }
  data = latest;
  windowQuery = query;
  onApply?.();
  cancelSemanticSearch();
  libraryState();
  platformOptions();
  if (directory.open) {
    populateDirectoryGenres(activeGenre);
    populateDirectoryTopics(activeTopic);
    populateDirectoryTags(activeTag);
    renderDirectory();
    directoryCombobox?.refresh();
  } else {
    directoryCombobox?.refresh();
  }
  browse(id);
  headerCombobox?.refresh();
}
async function curate(command) {
  await api(command);
  if (data.window && command.op === "hide") {
    const query = command.hidden ? { mode:"moderate", id:command.id } : { id:command.id };
    await refresh(command.id,query,()=>{ windowBack = []; });
  } else await refresh();
}
// BEGIN_ADMIN_UI_HELPERS
const ARCADE_SLOT_COUNT = 24;

function isSafeAccentColor(color) {
  return typeof color === "string" && /^#[0-9a-fA-F]{3,8}$/.test(color.trim());
}

function normalizeArcadeSlots(rawSlots, total = ARCADE_SLOT_COUNT) {
  const count = Number.isInteger(total) && total > 0 ? total : ARCADE_SLOT_COUNT;
  const out = Array(count).fill(null);
  if (!Array.isArray(rawSlots)) return out;
  for (let i = 0; i < count && i < rawSlots.length; i++) {
    const val = typeof rawSlots[i] === "string" ? rawSlots[i].trim() : "";
    out[i] = val || null;
  }
  return out;
}

function moveArcadeSlot(slots, index, delta) {
  const next = normalizeArcadeSlots(slots, Array.isArray(slots) && slots.length ? slots.length : ARCADE_SLOT_COUNT);
  const target = index + delta;
  if (!Number.isInteger(index) || !Number.isInteger(target)) return next;
  if (index < 0 || index >= next.length || target < 0 || target >= next.length) return next;
  const tmp = next[index];
  next[index] = next[target];
  next[target] = tmp;
  return next;
}

function parseOptionalFiniteNumber(raw) {
  if (raw == null || String(raw).trim() === "") return null;
  const num = Number(raw);
  return Number.isFinite(num) ? num : NaN;
}

function buildCabinetMovePayload(id, { mode = "world", slotX, slotY, slotIndex, worldX, worldY, reason = "admin-move" } = {}) {
  const cleanId = typeof id === "string" ? id.trim() : "";
  if (!cleanId) throw new Error("Cabinet ID is required.");
  const payload = {
    op: "cabinet_move",
    id: cleanId,
    reason: typeof reason === "string" && reason.trim() ? reason.trim() : "admin-move",
  };
  const includeSlot = mode === "slot" || mode === "both";
  const includeWorld = mode === "world" || mode === "both";
  if (includeSlot) {
    const sx = parseOptionalFiniteNumber(slotX);
    const sy = parseOptionalFiniteNumber(slotY);
    const si = parseOptionalFiniteNumber(slotIndex);
    if (sx == null || sy == null || si == null || Number.isNaN(sx) || Number.isNaN(sy) || Number.isNaN(si)) {
      throw new Error("Station X, Station Y, and Slot # must be finite numbers.");
    }
    if (!Number.isInteger(sx) || !Number.isInteger(sy) || !Number.isInteger(si) || si < 0) {
      throw new Error("Slot coordinates must be integers with Slot # >= 0.");
    }
    payload.slot = { x: sx, y: sy, slotIndex: si };
  }
  if (includeWorld) {
    const wx = parseOptionalFiniteNumber(worldX);
    const wy = parseOptionalFiniteNumber(worldY);
    if (wx == null || wy == null || Number.isNaN(wx) || Number.isNaN(wy)) {
      throw new Error("World X and World Y must be finite numbers.");
    }
    payload.worldPos = { x: wx, y: wy };
  }
  if (!payload.slot && !payload.worldPos) {
    throw new Error("Provide slot coordinates or world coordinates.");
  }
  return payload;
}

function buildCabinetShufflePayload({ mode = "nudge", cycles = 2, seed = "" } = {}) {
  const cleanMode = mode === "reroll" ? "reroll" : "nudge";
  const parsedCycles = Math.round(Number(cycles));
  const cleanCycles = Number.isFinite(parsedCycles) ? Math.min(3, Math.max(1, parsedCycles)) : 2;
  const cleanSeed = typeof seed === "string" ? seed.trim() : "";
  const payload = { op: "cabinet_shuffle", mode: cleanMode, cycles: cleanCycles };
  if (cleanSeed) payload.seed = cleanSeed;
  return payload;
}

function buildCabinetRerollPayload({ seed = "" } = {}) {
  const cleanSeed = typeof seed === "string" ? seed.trim() : "";
  const payload = { op: "cabinet_reroll", includeSeeds: true };
  if (cleanSeed) payload.seed = cleanSeed;
  return payload;
}

function formatPointPair(pt, xKey = "x", yKey = "y") {
  if (!pt || typeof pt !== "object") return "—";
  const x = Number(pt[xKey]);
  const y = Number(pt[yKey]);
  if (!Number.isFinite(x) || !Number.isFinite(y)) return "—";
  return `(${x}, ${y})`;
}

function formatSlotCoord(slot) {
  if (!slot || typeof slot !== "object") return "—";
  const x = Number(slot.x);
  const y = Number(slot.y);
  if (!Number.isFinite(x) || !Number.isFinite(y)) return "—";
  const idx = Number.isInteger(Number(slot.slotIndex)) && slot.slotIndex != null && slot.slotIndex !== ""
    ? ` · #${Number(slot.slotIndex)}`
    : "";
  return `(${x}, ${y})${idx}`;
}

function formatCabinetPlacementSummary(placement) {
  if (!placement || typeof placement !== "object") {
    return {
      placed: false,
      slotText: "Not placed",
      worldText: "—",
      offsetText: "—",
      accent: "",
      familyText: "—",
    };
  }
  const familyParts = [placement.kind, placement.vmFamily, placement.origin].filter(Boolean);
  return {
    placed: true,
    slotText: formatSlotCoord(placement.slot),
    worldText: formatPointPair(placement.worldPos, "x", "y"),
    offsetText: formatPointPair(placement.slotOffset, "dx", "dy"),
    accent: isSafeAccentColor(placement.familyAccent) ? placement.familyAccent.trim() : "",
    familyText: familyParts.length ? familyParts.join(" · ") : "—",
  };
}

function formatCabinetHistoryEntry(entry) {
  if (!entry || typeof entry !== "object") {
    return {
      seqLabel: "#?",
      reason: "unknown",
      timestamp: "",
      actor: "system",
      slotTransition: "— → —",
      worldTransition: "— → —",
      offsetTransition: "— → —",
      telemetryText: "",
    };
  }
  const seqLabel = Number.isFinite(Number(entry.seq)) ? `#${Number(entry.seq)}` : "#?";
  const reason = typeof entry.reason === "string" && entry.reason.trim() ? entry.reason.trim() : "unknown";
  const timestamp = typeof entry.timestamp === "string" ? entry.timestamp : "";
  const actor = typeof entry.actor === "string" && entry.actor.trim() ? entry.actor.trim() : "system";
  const slotTransition = `${formatSlotCoord(entry.prevSlot)} → ${formatSlotCoord(entry.nextSlot)}`;
  const worldTransition = `${formatPointPair(entry.prevWorldPos, "x", "y")} → ${formatPointPair(entry.nextWorldPos, "x", "y")}`;
  const offsetTransition = `${formatPointPair(entry.prevSlotOffset, "dx", "dy")} → ${formatPointPair(entry.nextSlotOffset, "dx", "dy")}`;
  const telemetry = entry.telemetry && typeof entry.telemetry === "object" ? entry.telemetry : null;
  const telemetryParts = [];
  if (telemetry?.mode) telemetryParts.push(`mode=${telemetry.mode}`);
  if (telemetry?.clusterId != null && telemetry.clusterId !== "") telemetryParts.push(`cluster=${telemetry.clusterId}`);
  if (telemetry?.seed != null && telemetry.seed !== "") telemetryParts.push(`seed=${telemetry.seed}`);
  if (Array.isArray(telemetry?.epicenters)) telemetryParts.push(`epicenters=${telemetry.epicenters.length}`);
  return {
    seqLabel,
    reason,
    timestamp,
    actor,
    slotTransition,
    worldTransition,
    offsetTransition,
    telemetryText: telemetryParts.join(" · "),
  };
}
// END_ADMIN_UI_HELPERS

function cabinetLocationEditor(x) {
  const details = el("details", null, "admin-cabinet-editor");
  details.open = true;
  details.append(el("summary", "Warehouse cabinet location"));

  const summaryBox = el("div", null, "cabinet-placement-summary");
  const status = el("p", "", "admin-status");
  status.role = "status";

  let currentPlacement = x.cabinetPlacement || null;

  const modeSelect = el("select");
  modeSelect.id = "cabinet-move-mode";
  modeSelect.setAttribute("aria-label", "Coordinate edit mode");
  for (const [val, labelText] of [
    ["world", "World coordinates (x, y)"],
    ["slot", "Slot coordinates (station x, y, slot #)"],
    ["both", "Both slot and world coordinates"],
  ]) {
    const opt = el("option", labelText);
    opt.value = val;
    modeSelect.append(opt);
  }

  const makeNumberInput = (id, labelText, value, { step = "1", min = null, max = null } = {}) => {
    const wrap = el("label", labelText, "admin-field");
    const input = el("input");
    input.id = id;
    input.type = "number";
    input.step = step;
    if (min != null) input.min = String(min);
    if (max != null) input.max = String(max);
    if (value != null && Number.isFinite(Number(value))) input.value = String(Number(value));
    wrap.append(input);
    return { wrap, input };
  };

  const slotXField = makeNumberInput("cabinet-slot-x", "Station X", currentPlacement?.slot?.x, { step: "1" });
  const slotYField = makeNumberInput("cabinet-slot-y", "Station Y", currentPlacement?.slot?.y, { step: "1" });
  const slotIdxField = makeNumberInput("cabinet-slot-index", "Slot #", currentPlacement?.slot?.slotIndex, { step: "1", min: 0, max: 23 });
  const worldXField = makeNumberInput("cabinet-world-x", "World X", currentPlacement?.worldPos?.x, { step: "any" });
  const worldYField = makeNumberInput("cabinet-world-y", "World Y", currentPlacement?.worldPos?.y, { step: "any" });

  const reasonWrap = el("label", "Reason", "admin-field");
  const reasonInput = el("input");
  reasonInput.id = "cabinet-move-reason";
  reasonInput.type = "text";
  reasonInput.value = "admin-move";
  reasonInput.maxLength = 64;
  reasonWrap.append(reasonInput);

  const slotGroup = el("div", null, "admin-field-grid");
  slotGroup.append(slotXField.wrap, slotYField.wrap, slotIdxField.wrap);
  const worldGroup = el("div", null, "admin-field-grid");
  worldGroup.append(worldXField.wrap, worldYField.wrap, reasonWrap);

  function syncModeVisibility() {
    const m = modeSelect.value;
    slotGroup.hidden = m === "world";
    worldGroup.hidden = m === "slot";
  }
  modeSelect.onchange = syncModeVisibility;

  function renderPlacement(placement) {
    currentPlacement = placement || null;
    const info = formatCabinetPlacementSummary(currentPlacement);
    summaryBox.replaceChildren();
    const row = el("div", null, "cabinet-summary-row");
    if (info.accent) {
      const swatch = el("span", "", "cabinet-accent-swatch");
      swatch.style.backgroundColor = info.accent;
      swatch.setAttribute("aria-label", "Family accent " + info.accent);
      row.append(swatch);
    }
    const accentLabel = info.accent ? `Accent ${info.accent}` : "Accent —";
    row.append(
      el("span", `Slot: ${info.slotText}`, "cabinet-meta-chip"),
      el("span", `World: ${info.worldText}`, "cabinet-meta-chip"),
      el("span", `Offset: ${info.offsetText}`, "cabinet-meta-chip"),
      el("span", accentLabel, "cabinet-meta-chip"),
    );
    if (info.familyText !== "—") {
      row.append(el("span", info.familyText, "cabinet-meta-chip"));
    }
    summaryBox.append(row);

    if (currentPlacement?.slot) {
      if (Number.isFinite(Number(currentPlacement.slot.x))) slotXField.input.value = String(Number(currentPlacement.slot.x));
      if (Number.isFinite(Number(currentPlacement.slot.y))) slotYField.input.value = String(Number(currentPlacement.slot.y));
      if (Number.isInteger(Number(currentPlacement.slot.slotIndex))) slotIdxField.input.value = String(Number(currentPlacement.slot.slotIndex));
    }
    if (currentPlacement?.worldPos) {
      if (Number.isFinite(Number(currentPlacement.worldPos.x))) worldXField.input.value = String(Number(currentPlacement.worldPos.x));
      if (Number.isFinite(Number(currentPlacement.worldPos.y))) worldYField.input.value = String(Number(currentPlacement.worldPos.y));
    }
  }

  renderPlacement(currentPlacement);
  syncModeVisibility();

  if (!currentPlacement) {
    apiGet({ placements: "1" }).then(res => {
      const list = Array.isArray(res?.placements) ? res.placements : [];
      const found = list.find(p => p && p.id === x.id);
      if (found) renderPlacement(found);
    }).catch(() => {});
  }

  const modeLabel = el("label", "Edit mode", "admin-field");
  modeLabel.append(modeSelect);

  const actions = el("div", null, "admin-actions");
  actions.append(
    button("Save location", async () => {
      const payload = buildCabinetMovePayload(x.id, {
        mode: modeSelect.value,
        slotX: slotXField.input.value,
        slotY: slotYField.input.value,
        slotIndex: slotIdxField.input.value,
        worldX: worldXField.input.value,
        worldY: worldYField.input.value,
        reason: reasonInput.value,
      });
      status.textContent = "Saving cabinet location…";
      const result = await api(payload);
      if (result?.placement) renderPlacement(result.placement);
      status.textContent = "Cabinet location saved.";
      await refresh(x.id);
    }, "cabinet-save-location", "primary"),
    button("Sync Registration", async () => {
      status.textContent = "Syncing slot registration…";
      const result = await api({ op: "cabinet_sync", id: x.id });
      if (result?.placement) renderPlacement(result.placement);
      status.textContent = "Registration synced to closest unselected slot.";
      await refresh(x.id);
    }, "cabinet-sync-registration"),
  );

  details.append(summaryBox, modeLabel, slotGroup, worldGroup, actions, status);
  return details;
}

function cabinetHistoryViewer(x) {
  const details = el("details", null, "admin-cabinet-history");
  details.append(el("summary", "Cabinet location history"));

  const status = el("p", "", "admin-status");
  status.role = "status";
  const list = el("ol", null, "cabinet-history-list");
  let loaded = false;

  async function loadHistory() {
    status.textContent = "Loading cabinet location history…";
    try {
      const res = await apiGet({ cabinet_history: x.id });
      const entries = Array.isArray(res?.history) ? res.history : [];
      loaded = true;
      list.replaceChildren();
      if (!entries.length) {
        status.textContent = "No location history recorded yet.";
        return;
      }
      status.textContent = `${entries.length} location ${entries.length === 1 ? "entry" : "entries"} recorded.`;
      for (const raw of entries) {
        const formatted = formatCabinetHistoryEntry(raw);
        const li = el("li", null, "cabinet-history-item");
        const head = el("div", null, "cabinet-history-head");
        head.append(
          el("strong", formatted.seqLabel),
          el("span", formatted.reason, "cabinet-history-reason"),
          el("span", formatted.actor, "cabinet-history-actor"),
        );
        if (formatted.timestamp) head.append(el("small", formatted.timestamp, "cabinet-history-time"));
        li.append(head);
        li.append(
          el("div", `Slot: ${formatted.slotTransition}`, "cabinet-history-line"),
          el("div", `World: ${formatted.worldTransition} · Offset: ${formatted.offsetTransition}`, "cabinet-history-line"),
        );
        if (formatted.telemetryText) {
          li.append(el("small", `Telemetry: ${formatted.telemetryText}`, "cabinet-history-telemetry"));
        }
        list.append(li);
      }
    } catch (error) {
      status.textContent = error.message || "Failed to load location history.";
    }
  }

  details.addEventListener("toggle", () => {
    if (details.open && !loaded) loadHistory();
  });

  const controls = el("div", null, "admin-actions");
  controls.append(button("Refresh history", loadHistory, "cabinet-history-refresh"));
  details.append(controls, status, list);
  return details;
}

// A feature change or catalog refresh may redraw this listing while
// the administrator is typing. Keep only the alias for this release.
let aliasDraft;
function curation(x) {
  const section = el("section",null,"curation");
  const input = el("input");
  input.id = "alias";
  input.value = aliasDraft?.id===x.id ? aliasDraft.value : x.name;
  input.oninput = ()=>{ aliasDraft = {id:x.id,value:input.value}; };
  input.maxLength = 256;
  input.setAttribute("aria-label","Default alias");
  const assign = button("Set default",()=>curate({op:"alias",alias:input.value,id:x.id}),"assign");
  const topControls = el("div", null, "curation-controls");
  topControls.append(
    button(x.featured ? "Unfeature" : "Feature",()=>curate({op:"feature",id:x.id,featured:!x.featured}),"feature"),
    input,
    assign,
  );
  if (x.namespace !== "id") topControls.append(button(x.hidden ? "Restore release" : "Hide release",
    ()=>curate({op:"hide",id:x.id,hidden:!x.hidden}),"hide-release"));
  for (const alias of aliases(x)) topControls.append(button("Remove · "+alias,()=>curate({op:"alias",alias,id:""})));
  topControls.append(button("Arcade & Warehouse Admin", () => groups("arcade"), "open-warehouse-admin"));
  section.append(
    el("h2","Store admin"),
    topControls,
    cabinetLocationEditor(x),
    cabinetHistoryViewer(x),
  );
  return section;
}

function allowanceEditor() {
  const section = el("section"), namespace = el("input");
  const label = el("label", "Personal or group namespace");
  namespace.value = data.actor.id;
  label.append(namespace);
  const usage = el("p"), fields = el("fieldset");
  usage.role = "status";
  const inputs = {};
  for (const [key, caption] of [["apps", "Listings"], ["storageBytes", "Package bytes"],
    ["uploadsPerMinute", "Uploads per minute"]]) {
    const field = el("label", caption), input = el("input");
    input.type = "number";
    input.min = "0";
    input.step = "1";
    input.required = true;
    inputs[key] = input;
    field.append(input);
    fields.append(field);
  }
  let revision = 0;
  fields.disabled = true;
  namespace.oninput = () => {
    revision++;
    fields.disabled = true;
    usage.textContent = "";
  };
  async function request(change) {
    const current = ++revision;
    const target = namespace.value.trim();
    fields.disabled = true;
    usage.textContent = "Checking publication limits…";
    try {
      const result = await api({ namespace: target, ...change });
      if (current !== revision) return;
      for (const [key, input] of Object.entries(inputs)) input.value = String(result.limits[key]);
      usage.textContent = (result.overridden ? "Custom limits. " : "Default limits. ") + publicationUsage(result);
      fields.disabled = false;
    } catch (error) {
      if (current === revision) usage.textContent = error.message;
    }
  }
  fields.append(button("Save limits", () => {
    const limits = {};
    for (const [key, input] of Object.entries(inputs)) {
      if (!input.reportValidity()) return;
      limits[key] = input.valueAsNumber;
    }
    return request({ op: "set_allowance", limits });
  }), button("Restore defaults", () => request({ op: "set_allowance", limits: null })));
  section.append(el("h3", "Publication limits"), label,
    button("Load limits", () => request({ op: "allowance" })), usage, fields);
  return section;
}

function arcadeLayoutEditor() {
  const section = el("section", null, "admin-arcade-section");
  const status = el("p", "Loading Arcade Room 24-slot layout…", "admin-status");
  status.role = "status";
  const list = el("ol", null, "arcade-slots-list");
  let slots = normalizeArcadeSlots([], ARCADE_SLOT_COUNT);

  const eligibleListings = asArray(data?.listings)
    .filter(item => item && !item.hidden && typeof item.id === "string" && item.id.trim())
    .slice()
    .sort((a, b) => String(a.title || a.id).localeCompare(String(b.title || b.id)));
  const listingIds = new Set(eligibleListings.map(item => item.id));

  function renderRows() {
    list.replaceChildren();
    for (let i = 0; i < ARCADE_SLOT_COUNT; i++) {
      const currentVal = slots[i] || "";
      const row = el("li", null, "arcade-slot-row");
      const slotLabel = el("span", `Slot ${i + 1}`, "arcade-slot-label");
      const select = el("select");
      select.id = `arcade-slot-${i}`;
      select.setAttribute("aria-label", `Arcade slot ${i + 1}`);

      const emptyOpt = el("option", "— Empty slot —");
      emptyOpt.value = "";
      select.append(emptyOpt);

      if (currentVal && !listingIds.has(currentVal)) {
        const extraOpt = el("option", `${currentVal} (current)`);
        extraOpt.value = currentVal;
        select.append(extraOpt);
      }
      for (const item of eligibleListings) {
        const opt = el("option", `${item.title || item.id} (${item.id})`);
        opt.value = item.id;
        select.append(opt);
      }
      select.value = currentVal;
      select.onchange = () => {
        slots[i] = select.value.trim() || null;
      };

      const upBtn = button("↑", () => {
        slots = moveArcadeSlot(slots, i, -1);
        renderRows();
      }, `arcade-slot-up-${i}`, "arcade-slot-btn");
      upBtn.setAttribute("aria-label", `Move slot ${i + 1} up`);
      upBtn.disabled = i === 0;

      const downBtn = button("↓", () => {
        slots = moveArcadeSlot(slots, i, 1);
        renderRows();
      }, `arcade-slot-down-${i}`, "arcade-slot-btn");
      downBtn.setAttribute("aria-label", `Move slot ${i + 1} down`);
      downBtn.disabled = i === ARCADE_SLOT_COUNT - 1;

      const clearBtn = button("Clear", () => {
        slots[i] = null;
        renderRows();
      }, `arcade-slot-clear-${i}`, "arcade-slot-btn");
      clearBtn.setAttribute("aria-label", `Clear slot ${i + 1}`);

      row.append(slotLabel, select, upBtn, downBtn, clearBtn);
      list.append(row);
    }
  }

  async function loadLayout() {
    status.textContent = "Loading Arcade Room 24-slot layout…";
    try {
      const res = await apiGet({ arcade_layout: "1" });
      slots = normalizeArcadeSlots(res?.slots, ARCADE_SLOT_COUNT);
      renderRows();
      const filled = slots.filter(Boolean).length;
      status.textContent = `Loaded 24 Arcade slots (${filled} assigned).`;
    } catch (error) {
      renderRows();
      status.textContent = error.message || "Failed to load Arcade layout.";
    }
  }

  const actions = el("div", null, "admin-actions");
  actions.append(
    button("Save Arcade Layout", async () => {
      status.textContent = "Saving Arcade Room layout…";
      const normalized = normalizeArcadeSlots(slots, ARCADE_SLOT_COUNT);
      const res = await api({ op: "arcade_layout", slots: normalized });
      slots = normalizeArcadeSlots(res?.slots || normalized, ARCADE_SLOT_COUNT);
      renderRows();
      status.textContent = "Arcade Room layout saved (24 slots).";
    }, "arcade-layout-save", "primary"),
    button("Reload slots", loadLayout, "arcade-layout-reload"),
  );

  section.append(
    el("h2", "Arcade Room (24 Slots)"),
    el("p", "Choose which apps occupy Super's 24 Arcade Room cabinets and rearrange their order."),
    actions,
    status,
    list,
  );
  loadLayout();
  return section;
}

function warehouseControlsPanel() {
  const section = el("section", null, "admin-warehouse-section");
  const status = el("p", "", "admin-status");
  status.role = "status";

  const modeSelect = el("select");
  modeSelect.id = "warehouse-shuffle-mode";
  modeSelect.setAttribute("aria-label", "Shuffle mode");
  for (const [val, text] of [
    ["nudge", "Nudge (relative to initial placement)"],
    ["reroll", "Reroll (1-by-1 full replacement cycles)"],
  ]) {
    const opt = el("option", text);
    opt.value = val;
    modeSelect.append(opt);
  }
  const modeLabel = el("label", "Shuffle mode", "admin-field");
  modeLabel.append(modeSelect);

  const cyclesInput = el("input");
  cyclesInput.id = "warehouse-shuffle-cycles";
  cyclesInput.type = "number";
  cyclesInput.min = "1";
  cyclesInput.max = "3";
  cyclesInput.step = "1";
  cyclesInput.value = "2";
  const cyclesLabel = el("label", "Cycles (1–3)", "admin-field");
  cyclesLabel.append(cyclesInput);

  const shuffleSeedInput = el("input");
  shuffleSeedInput.id = "warehouse-shuffle-seed";
  shuffleSeedInput.type = "text";
  shuffleSeedInput.placeholder = "Optional deterministic seed";
  const shuffleSeedLabel = el("label", "Shuffle seed", "admin-field");
  shuffleSeedLabel.append(shuffleSeedInput);

  const shuffleGrid = el("div", null, "admin-field-grid");
  shuffleGrid.append(modeLabel, cyclesLabel, shuffleSeedLabel);

  const shuffleActions = el("div", null, "admin-actions");
  shuffleActions.append(
    button("Shuffle Warehouse", async () => {
      const payload = buildCabinetShufflePayload({
        mode: modeSelect.value,
        cycles: cyclesInput.value,
        seed: shuffleSeedInput.value,
      });
      status.textContent = `Running warehouse shuffle (${payload.mode}, ${payload.cycles} cycles)…`;
      const res = await api(payload);
      const moved = Array.isArray(res?.placements) ? res.placements.length : (res?.count ?? "");
      status.textContent = moved !== "" ? `Warehouse shuffle complete (${moved} cabinets updated).` : "Warehouse shuffle complete.";
      await refresh();
    }, "warehouse-shuffle-run", "primary"),
  );

  const rerollSeedInput = el("input");
  rerollSeedInput.id = "warehouse-reroll-seed";
  rerollSeedInput.type = "text";
  rerollSeedInput.placeholder = "Optional migration seed";
  const rerollSeedLabel = el("label", "Migration reroll seed", "admin-field");
  rerollSeedLabel.append(rerollSeedInput);

  const rerollActions = el("div", null, "admin-actions");
  rerollActions.append(
    button("Migration Reroll", async () => {
      const payload = buildCabinetRerollPayload({ seed: rerollSeedInput.value });
      status.textContent = "Running warehouse migration reroll…";
      const res = await api(payload);
      const count = Array.isArray(res?.placements) ? res.placements.length : (res?.count ?? "");
      status.textContent = count !== "" ? `Migration reroll complete (${count} cabinets placed).` : "Migration reroll complete.";
      await refresh();
    }, "warehouse-reroll-run"),
  );

  const simLink = link("Open Warehouse Placement Simulator ↗", "/try/warehouse-sim/");
  simLink.id = "warehouse-sim-link";
  simLink.className = "action-link";

  section.append(
    el("h2", "Warehouse Controls"),
    el("p", "Run multi-cycle shuffles, trigger a full migration reroll, or preview placement dynamics in the interactive map simulator."),
    el("h3", "Shuffle Warehouse"),
    shuffleGrid,
    shuffleActions,
    el("h3", "Migration Reroll"),
    rerollSeedLabel,
    rerollActions,
    el("p", null, "admin-sim-row"),
    status,
  );
  section.querySelector(".admin-sim-row").append(simLink);
  return section;
}

function groups(initialTabOrPage = "groups", pageArg = data) {
  const isPageObj = initialTabOrPage && typeof initialTabOrPage === "object";
  const activeTab = !isPageObj && ["groups", "arcade", "warehouse"].includes(initialTabOrPage)
    ? initialTabOrPage
    : "groups";
  const page = isPageObj ? initialTabOrPage : pageArg;
  const box = $("#form");
  const error = el("p"); error.id = "form-error"; error.role = "alert";

  const tabBar = el("div", null, "admin-modal-tabs");
  tabBar.setAttribute("role", "tablist");
  for (const [key, labelText] of [
    ["groups", "Groups & Limits"],
    ["arcade", "Arcade Room (24 Slots)"],
    ["warehouse", "Warehouse Controls"],
  ]) {
    const tabBtn = button(labelText, () => groups(key), `admin-tab-${key}`, "admin-tab-btn");
    tabBtn.setAttribute("role", "tab");
    tabBtn.setAttribute("aria-selected", String(activeTab === key));
    tabBtn.setAttribute("aria-pressed", String(activeTab === key));
    tabBar.append(tabBtn);
  }

  box.replaceChildren(tabBar, error);

  if (activeTab === "arcade") {
    box.append(arcadeLayoutEditor());
  } else if (activeTab === "warehouse") {
    box.append(warehouseControlsPanel());
  } else {
    const group = el("input"), member = el("input");
    group.id = "group"; member.id = "member";
    group.placeholder = "g-studio"; member.placeholder = "u-…";
    const change = async (op,namespace,member)=>{
      await curate({op,namespace,member});
      groups("groups", data);
    };
    const a = el("label","Group namespace"), b = el("label","Publisher ID");
    a.append(group); b.append(member);
    box.append(el("h2","Group publishers"),
      el("p","Grant an ID permission to publish and update all releases in a group. Removing access leaves existing releases available."),
      a,b,button("Grant access",()=>change("grant",group.value.trim(),member.value.trim()),"grant","primary"));
    if ((data.privateAllowances || data.publicAllowances) && data.actor.admin) box.append(allowanceEditor());
    if (page !== data) box.append(button("First grants", () => groups("groups", data)));
    if (page.grantCursor) box.append(button("Next grants", async () => {
      const result = await api({ op: "publisher_grants", cursor: page.grantCursor });
      if (box.contains(group) && $("#modal").open) groups("groups", result);
    }));
    for (const team of (page.groups || [])) {
      box.append(el("h3",team.namespace));
      for (const id of team.members) {
        const who = el("small",null,"path");
        who.append(publisherName(id,true));
        box.append(who,button("Revoke",()=>change("revoke",team.namespace,id)));
      }
    }
  }
  if (!$("#modal").open) $("#modal").showModal();
}
function publish(existing) {
  publishForm($("#form"),data,async command=>{
    const {id} = await putRelease(command,api);
    cancelSemanticSearch();
    headerCombobox?.close();
    directoryCombobox?.close();
    publisher = "";
    tab = "all";
    activeMood = "";
    activeGenre = "";
    activeTopic = "";
    activeTag = "";
    activeMechanic = "";
    if ($("#directory-genre")) $("#directory-genre").value = "";
    if ($("#directory-topic")) $("#directory-topic").value = "";
    if ($("#directory-tag")) $("#directory-tag").value = "";
    if ($("#list-topic")) $("#list-topic").value = "";
    if ($("#list-tag")) $("#list-tag").value = "";
    $("#search").value = $("#platform").value = "";
    syncTaxonomyUrl();
    $("#modal").close();
    if (data.window) await refresh(id,{id},()=>{ windowBack = []; });
    else await refresh(id);
    $("#title")?.scrollIntoView({block:"center"});
  },existing,async (command)=>{
    const result = await api(command);
    if (command?.op === "rollback") await refresh(command.id);
    return result;
  });
  $("#modal").showModal();
}

async function download(x) {
  const file = await api({op:"download",id:x.id});
  if (x.sha256) {
    const hash = new Uint8Array(await crypto.subtle.digest("SHA-256",await file.arrayBuffer()));
    if (Array.from(hash,b=>b.toString(16).padStart(2,"0")).join("") !== x.sha256)
      throw new Error("The package changed. Refresh the listing and try again.");
  }
  if (!(await tryNativeDownload({ blob: file, filename: x.filename, mime: file.type || "application/octet-stream" }))) {
    const a = el("a");
    a.href = URL.createObjectURL(file);
    a.download = x.filename;
    a.click();
    setTimeout(()=>URL.revokeObjectURL(a.href),30000);
  }
  await refresh();
}
const beginVisit = presenceClient(api);
let playerActive = false;
let gameFullscreen=null;
function enterGameFullscreen() {
  // Only a real Play gesture can request the browser surface. The modal
  // fills the viewport independently when a host declines the request.
  if (!document.fullscreenEnabled || document.fullscreenElement ||
      !navigator.userActivation?.isActive || window!==window.top) return;
  const root=document.documentElement;
  const request=root.requestFullscreen({navigationUI:"hide"}).then(()=>true,()=>false);
  gameFullscreen=request;
}
function releaseGameFullscreen() {
  const request=gameFullscreen;
  gameFullscreen=null;
  request?.then(granted=>{
    if (granted && !playerActive && document.fullscreenElement===document.documentElement)
      document.exitFullscreen().catch(()=>{});
  });
}
async function launch(x,shard) {
  if (!Number.isSafeInteger(shard) || shard < 1 || shard > x.shards) throw new Error("Choose a valid shard.");
  send("launch");
  if (app.records()?.launch !== x.id) throw new Error("Select a release first.");
  if (!rooms.has(x.id) && openConversation(x)) return;
  const local = x.namespace === "id";
  $("#player").classList.toggle("immersive", local && (isGame(x) || racing(x) || x.id==="super"));
  const external = $("#external"), frame = $("#session");
  $("#stop").textContent = local ? "Close" : "End session";
  $("#stop").setAttribute("aria-label",local?"Close "+x.title:"End session");
  $("#playing").textContent = x.title + (x.shards > 1 ? " · Shard "+shard : "");
  frame.hidden = !local;
  external.hidden = local;
  if (local) {
    const localLaunch = safeLocalLaunch(x.launch);
    if (!localLaunch) throw new Error("Invalid launch destination.");
    recordRecentPlay(x.id);
    frame.src = roomLink(localLaunch,x.id);
  }
  else {
    const launchUrl = safeHttpUrl(x.launch);
    external.replaceChildren(launchUrl ? "You are opening a publisher’s site. End this launcher session when you finish." :
      "Checked in. Run the downloaded app on your device, then end this session when you finish.");
    if (launchUrl) {
      const destination = link("Continue to "+launchUrl.host+" ↗",launchUrl.href);
      external.append(el("br"),destination);
    }
  }
  session = data.actor.guest ? null : beginVisit({id:x.id,shard,owner:data.actor.id});
  playerActive = true;
  $("#player").showModal();
  if ($("#player").classList.contains("immersive")) enterGameFullscreen();
  if (session) await ping(session);
  else api({op:"open",id:x.id}).catch(()=>{});
}
function leave(hidden = false) {
  if (!playerActive) return;
  playerActive = false;
  releaseGameFullscreen();
  $("#session").removeAttribute("src");
  $("#session").hidden = true;
  const previous = directoryState;
  directoryState = undefined;
  if (previous) {
    tab = previous.tab;
    publisher = previous.publisher;
    activeGenre = previous.genre || "";
    activeTopic = previous.topic || "";
    activeTag = previous.tag || "";
    activeMechanic = previous.mechanic || "";
    activeMood = previous.mood || "";
    $("#search").value = previous.search;
    $("#platform").value = previous.platform;
    browse(previous.id);
    openDirectory("", "", previous);
  }
  const s = session;
  session = null;
  const done = s?.leave() ?? Promise.resolve();
  done.then(()=>{
    if (!hidden && !document.hidden && !playerActive) return refresh();
  }).catch(error=>{ if (!hidden && !playerActive) report(error); });
}
$("#player").onclose = ()=>{ if (!$("#player").open) leave(); };
function canEndSession() {
  return !$("#session").contentDocument?.querySelector("#surface[data-unsaved]") ||
    confirm("End this session and discard unsaved edits?");
}
$("#player").oncancel = event=>{ if (!canEndSession()) event.preventDefault(); };
$("#stop").onclick = ()=>{ if (canEndSession()) $("#player").close(); };
$("#close").onclick = ()=>$("#modal").close();
function sendPresenceBeacon(payload) {
  if (!payload || typeof navigator?.sendBeacon !== "function") return false;
  try {
    const url = community ? "./api?community=1" : "./api";
    const body = new Blob([JSON.stringify(payload)], { type: "application/json" });
    return navigator.sendBeacon(url, body);
  } catch {
    return false;
  }
}
document.addEventListener("visibilitychange", () => {
  if (!session) return;
  if (document.visibilityState === "hidden") {
    const payload = session.command?.("ping", { throttled: true });
    if (!sendPresenceBeacon(payload)) ping(session, { throttled: true });
  } else {
    ping(session, { throttled: true });
  }
});
window.addEventListener("pagehide",()=>{
  if (session) {
    const payload = session.command?.("leave");
    if (payload) sendPresenceBeacon(payload);
    $("#player").close();
    leave(true);
  }
});
// Lease renewals are explicit commands, independent of read scheduling.
async function ping(target, opts = {}) {
  try { await target.ping(opts); }
  catch (error) {
    if (target === session) report(error);
  }
}
setInterval(()=>{ if (session) ping(session, { throttled: Boolean(document.hidden) }); },30000);

async function start() {
  // Keep the transport fragment before browse() selects a catalog listing.
  const incomingID = location.hash;
  const params = new URLSearchParams(location.search);
  const initialGenre = parseGenreParam(location.search);
  const initialTopic = parseTopicParam(location.search);
  const initialTag = parseTagParam(location.search);
  const initialMechanic = parseMechanicParam(location.search);
  activeGenre = initialGenre;
  activeTopic = initialTopic;
  activeTag = initialTag;
  activeMechanic = initialMechanic;
  [app,data] = await Promise.all([WebWasmApp.load("./launchpad.wasm"),api()]);
  if (accounts && data.actor.guest && !hasOverride(params)) {
    const provider=await import("./device-id.mjs");
    if (await provider.openDeviceSession()) data=await api();
  }
  if (data.window) {
    const focus = ["id","namespace","name","alias"].filter(key=>params.has(key));
    if (focus.length) windowQuery = Object.fromEntries(focus.map(key=>[key,params.get(key)]));
    else if (params.has("publisher")) windowQuery = { mode:"publisher",publisher:params.get("publisher") };
    if (Object.keys(windowQuery).length) {
      try { data = await api(); }
      catch (error) { windowQuery = {}; report(error); }
    }
    installCatalogWindow();
  }
  libraryState();
  window.addEventListener("id-saves-restored",({detail})=>{
    if (detail?.kind!=="app") return;
    const bookmarks=data.actor.guest && detail.names?.includes(key());
    if (bookmarks) libraryState();
    if (bookmarks || shelf==="device") browse();
  });
  const shelfEl = $("#shelf");
  if (shelfEl) {
    const shelfBtns = shelfEl.querySelectorAll("button[data-shelf]");
    syncPressedStates(shelfBtns, b => b.dataset.shelf === shelf);
    installFilterArrowNav(shelfEl, "button[data-shelf]");
    for (const btn of shelfBtns) {
      btn.onclick = () => {
        shelf = btn.dataset.shelf;
        $("#search").value = $("#platform").value = "";
        browse();
      };
    }
  }
  const publisherEl = $("#publisher");
  if (publisherEl) installFilterArrowNav(publisherEl, "button");
  ensureFilterButtonType($("#directory-reset"));
  $("#notice").textContent = "";
  if (params.has("publisher")) {
    const ns = params.get("publisher");
    if (entries().some(x=>x.namespace === ns)) publisher = ns;
    else $("#notice").textContent = "Publisher unavailable. Showing all releases.";
  }
  const alias = params.get("alias")?.normalize("NFC");
  const byName = data.listings.find(x=>x.namespace === params.get("namespace") &&
    x.name === params.get("name")?.normalize("NFC"));
  const id = byName?.id ?? (alias ? (Object.hasOwn(data.aliases,alias) ? data.aliases[alias] : "") : params.get("id"));
  if ((id === "irc" || id === "forums") && params.has("room")) rooms.set(id,params.get("room"));
  if ((alias || id || params.has("namespace")) && !data.listings.some(x=>x.id === id)) {
    $("#notice").textContent = "Listing not found. Choose a release from the catalog.";
  }
  $("#identity").textContent = "My account";
  $("#copy").hidden = false;
  $("#copy").onclick = async ()=>{
    try { await navigator.clipboard.writeText(data.actor.id); $("#copy").textContent = "Copied"; }
    catch { $("#copy").textContent = "Clipboard unavailable"; }
  };
  $("#manage").hidden = !data.actor.admin;
  if (data.actor.admin) $("#manage").textContent = "Admin";
  $("#manage").onclick = () => groups();
  const sharedAudio = getSharedAudio();
  const audioButton = $("#audio-prefs");
  if (audioButton) {
    const syncAudioLabel = prefs => {
      const anyOn = prefs.sfx || prefs.music;
      audioButton.textContent = anyOn ? "Audio" : "Muted";
      audioButton.setAttribute("aria-pressed", String(anyOn));
    };
    syncAudioLabel(sharedAudio.getPrefs());
    sharedAudio.onPrefs(syncAudioLabel);
    audioButton.onclick = () => {
      sharedAudio.unlock();
      sharedAudio.openSettings(audioButton);
    };
  }
  $("#publish").disabled = false;
  $("#publish").onclick = ()=>data.actor.guest ? accountDialog() : publish();
  if (accounts) {
    $(".home").hidden = true;
    if (document.body.hasAttribute("data-people") && !hasOverride(params)) {
      const owner=data.actor.guest ? null : data.actor.id;
      const strip=el("div",null,"id-account-strip");
      strip.id="active-profile";
      if (owner) strip.append(el("small","Signed in"),personBadge(owner,owner));
      else strip.append(el("small","Signed out · device saves stay separate"));
      strip.append(button(owner?"Edit profile":"Names & colors",()=>inspectPerson(owner,owner),"profile-settings"));
      $("main").prepend(strip);
    }
    $("#manage-ids").hidden = !!data.actor.guest;
    $("#manage-ids").textContent="Link or switch IDs";
    $("#manage-ids").onclick = ()=>manageIDs(data.actor.id);
    $("#account").hidden = false;
    $("#account").textContent = data.actor.guest ? "Sign in" : "Sign out";
    $("#account").onclick = ()=>data.actor.guest ? accountDialog() : signOut().catch(report);
    if (data.actor.guest) {
      $("#copy").hidden = true;
      $("#identity").textContent = "Guest · Sign in to post or publish";
      if (!hasOverride(params)) {
        import("./device-id.mjs").then(provider=>provider.ensureDeviceID()).then(id=>{
          $("#identity").textContent = "Device account";
          $("#copy").hidden = false;
          $("#copy").onclick = async ()=>{
            try { await navigator.clipboard.writeText("u-"+id); $("#copy").textContent = "Copied"; }
            catch { $("#copy").textContent = "Clipboard unavailable"; }
          };
        }).catch(()=>{ $("#identity").textContent = "Device ID unavailable · Sign in for your account"; });
      }
    }
  }
  if (data.actor.admin && hasCommunity) {
    const scope = $("#scope");
    scope.hidden = false;
    const swap = el("a",community ? "Open private store" : "Manage public store");
    swap.href = community ? "./" : "?community=1";
    scope.append(community ? "Public store · Releases are visible to everyone. " : "Private store · ",swap);
  }
  setupHome();
  if (!$("#hide-first-load-notice")) {
    const fallbackHost = $("main footer") || document.body;
    fallbackHost?.append(buildStoreNoticeControls());
  }
  const showID = installIDLinks({
    listings:entries, actor:()=>data.actor,
    people:document.body.hasAttribute("data-people") && !hasOverride(params),
    chooseListing(item) {
      if (!entries().includes(item)) return;
      cancelSemanticSearch("header");
      tab = "all";
      publisher = "";
      clearIncompatibleAppFilters(item);
      $("#search").value = $("#platform").value = "";
      browse(item.id);
      if (item.namespace === "id" && safeLocalLaunch(item.launch) && item.shards === 1 && selected() === item)
        launch(item,1).catch(report);
      else focusListing();
    },
  });
  openIdShortcut = (raw) => showID.open(raw);
  $("#platform").onchange = ()=>browse();
  if ($("#catalog-sort")) $("#catalog-sort").onchange = ()=>browse(null);
  headerCombobox = createSearchCombobox({
    input: $("#search"),
    listbox: $("#search-listbox"),
    status: $("#search-status"),
    idPrefix: "search-opt",
    getSuggestions: (q) => getComboboxSuggestions(q, "header", (x) => !x.hidden),
    onQueryChange: (q) => {
      browse();
      scheduleSemanticSearch("header", q, () => {
        if ($("#search").value.trim() === q) {
          browse();
          headerCombobox?.refresh();
        }
      });
    },
    onSelectApp: (item) => {
      if (!entries().includes(item)) return;
      cancelSemanticSearch("header");
      tab = "all";
      publisher = "";
      clearIncompatibleAppFilters(item);
      $("#search").value = $("#platform").value = "";
      browse(item.id);
      ($("#launch") ?? $("#title"))?.focus?.({ preventScroll: true });
      $("#detail").scrollIntoView({ block: "start" });
    },
    onSelectFilter: (filter) => applyComboboxFilter(filter, false),
    onSelectAtlas: openAtlasResult,
    onIdShortcut: (raw) => showID.open(raw),
    onFallbackKey: (event) => {
      if (!visible.length) return;
      if (event.key === "ArrowDown" || event.key === "Enter") {
        event.preventDefault();
        const card = $("#cards [aria-current=true]");
        (event.key === "Enter" ? $("#launch") ?? card : card)?.focus();
      }
    },
    isSignedIn: canSearchAtlas,
    fetchAtlas: fetchAtlasSuggestions,
    atlasDebounceMs: ATLAS_DEBOUNCE_MS,
  });
  // The list is one tab stop. Arrow keys work in both the horizontal
  // touch layout and the desktop column. Tab reaches the selected action.
  $("#cards").onkeydown = event=>{
    if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey || !visible.length) return;
    const keys = new Map([["ArrowLeft","prev"],["ArrowUp","prev"],["ArrowRight","next"],["ArrowDown","next"],
      ["Home","select\t"+visible[0].id],["End","select\t"+visible.at(-1).id]]);
    if (!keys.has(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    choose(keys.get(event.key));
    $("#cards [aria-current=true]")?.focus({preventScroll:true});
  };
  $("#next").onclick = ()=>choose("next");
  $("#prev").onclick = ()=>choose("prev");
  const browseNav = $(".tools nav");
  const browseFilters = [...document.querySelectorAll(".tools nav button[data-tab]")];
  syncPressedStates(browseFilters, b => tab === b.dataset.tab);
  if (browseNav) installFilterArrowNav(browseNav, "button[data-tab]");
  for (const b of browseFilters) b.onclick = ()=>{
    publisher = "";
    tab = b.dataset.tab;
    if (tab === "saved") {
      shelf = "saved";
      activeMood = activeGenre = $("#directory-genre").value = "";
      syncGenreUrl("");
      $("#search").value = $("#platform").value = "";
    }
    browse();
  };
  window.addEventListener("keydown",e=>{
    if ($("dialog[open]") || e.target.closest("input,select,textarea,button,a,summary") || e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      choose(e.key === "ArrowUp" ? "prev" : "next");
    }
    if (e.key === "Enter") $("#launch")?.click();
  });
  platformOptions();
  browse(id ?? (accounts || publisher || data.actor.guest ? undefined : "irc"));
  if (!storeNoticeShown) {
    storeNoticeShown = true;
    const cur = selected();
    const p = resolveListingProvenance(cur);
    showWebNoticeToast({
      container: document.body,
      title: cur?.title || "ID Launchpad",
      license: p.license,
      licenseUrl: safeHttpUrl(p.licenseUrl)?.href || undefined,
      author: p.author,
      copyright: p.copyright,
      sourceUrl: safeHttpUrl(p.upstreamSourceUrl)?.href || safeHttpUrl(p.sourceUrl)?.href || undefined,
      vendorUrl: safeHttpUrl(p.vendorUrl)?.href || undefined,
      onHideChange: () => syncStoreNoticeToggle(),
      onOpenNotices: () => openStoreNoticesDialog(selected()),
    });
  }
  if (accounts && !data.actor.guest) {
    openSameMachineApprovalListener(data.actor.id);
  }
  const approveLinkTicket = params.get("approve-link") || "";
  if (accounts && /^[a-f0-9]{64}$/.test(approveLinkTicket)) {
    if (data.actor.guest) {
      history.replaceState(null,"",location.pathname+"?approve-link="+approveLinkTicket);
      accountDialog();
    } else {
      approveSameMachineLink(approveLinkTicket,data.actor.id);
    }
  } else if (accounts && /^[a-f0-9]{64}$/.test(params.get("android") || "")) {
    if (data.actor.guest) {
      // browse() canonicalizes the URL to a listing. Preserve only this
      // public request ID across the reload following a fresh sign-in.
      history.replaceState(null,"",location.pathname+"?android="+params.get("android"));
      accountDialog({androidApproval:params.get("android")});
    }
    else approveAndroid(params.get("android"),data.actor.id);
  } else if (accounts && params.get("profile")==="1" && document.body.hasAttribute("data-people")) {
    const owner=data.actor.guest ? null : data.actor.id;
    inspectPerson(owner,owner);
  } else if (accounts && !data.actor.guest && params.get("connected")==="1" &&
      (!params.has("account") || /IDLaunchpadAndroid\//.test(navigator.userAgent)) && !params.has("pair")) {
    // Native Credential Manager returns via ?account=1&connected=1.
    // The fresh store API has confirmed the WebView session. Both success
    // routes finish on the home screen, with linking available in Account.
    const notice=$("#notice");
    notice.textContent="Signed in to this app";
    $(".tools").before(notice);
  } else if (accounts && params.get("account")==="1") {
    const app=/IDLaunchpadAndroid\//.test(navigator.userAgent);
    if (app && params.get("pair")==="1") accountDialog({browser:true,switchFrom:data.actor.guest ? undefined : data.actor.id});
    else if (data.actor.guest) {
      accountDialog();
      if (app && params.get("connected")==="1")
        $("#form-error").textContent="Launchpad couldn’t confirm your session. Try another sign-in option.";
    } else if (params.get("link")==="1" || params.get("manage")==="1") {
      manageIDs(data.actor.id);
    } else if (document.body.hasAttribute("data-people")) {
      inspectPerson(data.actor.id,data.actor.id);
    } else manageIDs(data.actor.id);
  } else if (accounts && params.get("signin")==="1") {
    if (data.actor.guest) accountDialog();
    else if (document.body.hasAttribute("data-people")) inspectPerson(data.actor.id,data.actor.id);
    else manageIDs(data.actor.id);
  } else if (params.get("apps")==="1" || params.has("category") || params.has("q") || (!id && Boolean(initialGenre || initialTopic || initialTag || initialMechanic))) {
    openDirectory(params.get("category") || "",params.get("q") || "",undefined,"@"+(params.get("mode") || ""),initialGenre,initialTopic,initialTag,initialMechanic);
  }
  if (incomingID.startsWith("#collection=")) {
    try {
      const sharedCol = decodeCollectionShareFragment(incomingID);
      upsertCollection(sharedCol);
      collectionStatus = `Imported shared collection "${sharedCol.title}" (${sharedCol.items.length} items).`;
      renderCollectionsChrome();
      const panel = $("#collections-panel");
      if (panel) panel.open = true;
      $("#notice").textContent = collectionStatus;
    } catch (err) {
      $("#notice").textContent = "Invalid collection share link: " + err.message;
    }
  } else if (!document.querySelector("dialog[open]")) showID.fragment(incomingID);
  // Refresh counters in place. Discard reads overtaken by a user action.
  let resume = false, readError;
  document.addEventListener("visibilitychange",()=>{ if (document.hidden) resume = true; });
  updates = watchReads({
    interval:60000,
    enabled:()=>!refreshing && !$("dialog[open]"),
    read:async signal=>({generation,x:selected(),snapshot:await api(undefined,signal)}),
    apply({generation:request,x,snapshot}) {
      if (request !== generation) return;
      if (readError && $("#notice").textContent === readError) $("#notice").textContent = "";
      readError = undefined;
      if (snapshot.actor.id !== data.actor.id || snapshot.actor.admin !== data.actor.admin) return location.reload();
      const revisions = catalog => catalog.listings
        .filter(item=>pins.has(item.id) || data.following.includes(item.namespace))
        .map(item=>[item.id,item.version,item.sha256,item.hidden]);
      if (resume || data.window || JSON.stringify(snapshot.following) !== JSON.stringify(data.following) ||
          JSON.stringify(snapshot.library) !== JSON.stringify(data.library) ||
          JSON.stringify(revisions(snapshot)) !== JSON.stringify(revisions(data))) {
        const id = app.snapshot();
        data = snapshot;
        cancelSemanticSearch();
        libraryState();
        if (resume) platformOptions();
        directoryCombobox?.refresh();
        resume = false;
        browse(id);
        headerCombobox?.refresh();
        return;
      }
      if (!x) return;
      const latest = snapshot.listings.find(row=>row.id === x.id);
      if (latest && selected() === x) {
        for (const k of ["active","users","opens","playHours","replays","peak","shardPeak","downloads","activeByShard"]) x[k] = latest[k];
        if (latest.playMs != null) x.playMs = latest.playMs;
        if (latest.playMinutes != null) x.playMinutes = latest.playMinutes;
        $("#detail .stats")?.replaceWith(facts(statRows(x),"stats"));
        const cardBtn = [...$("#cards").children].find(node => node.dataset?.id === x.id);
        syncCardStats(cardBtn, x);
      }
    },
    onError(error) {
      if (!$("dialog[open]")) { readError = error.message; report(error); }
    },
  });
  if (
    !privateStoreHost && "serviceWorker" in navigator &&
    /^https?:$/.test(location.protocol) &&
    !hasOverride(new URLSearchParams(location.search))
  ) {
    navigator.serviceWorker.register("/try/store/sw.js", { scope: "/try/" }).catch(() => {});
  }
}
const storeLayoutEl = $(".layout");
const initialLayoutPrefs = loadLayoutPrefs();
const syncStoreSidebarClass = (collapsed) => {
  storeLayoutEl?.classList.toggle("sidebar-collapsed", Boolean(collapsed));
};
syncStoreSidebarClass(Boolean(initialLayoutPrefs?.appCustomButtons?.__sidebars?.store));
bindSidebarToggle({
  sidebar: $("#store-sidebar"),
  closeButton: $("#store-sidebar-close"),
  reopenButton: $("#store-sidebar-reopen"),
  key: "store",
  onChange(collapsed) {
    syncStoreSidebarClass(collapsed);
    saveLayoutPrefs({ sidebarCollapsed: Boolean(collapsed) });
  },
});
start().catch(e=>report(new Error("Could not load Launchpad. Reload after signing in. "+e.message)));
