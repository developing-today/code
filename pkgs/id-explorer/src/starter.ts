import { relayHosts } from "../player/club/iroh-relays.mjs";

import { hasOverride, withTarget } from "../community/target.mjs";
import { appPath } from "../community/recents.mjs";
import { bundled } from "./bundled.mjs";
import vendoredCartridgesIndex from "./vendored-cartridges.json" with { type: "json" };

const launches = new Set(bundled.map((app) => app.launch));

interface VendoredCartridgeRecord {
  cartridgeId?: string;
  sha256?: string;
  mirrored?: boolean;
  vendorUrl?: string;
  upstreamUrl?: string;
}

const vendoredCartridgesById = new Map<string, VendoredCartridgeRecord>();
const vendoredCartridgesBySha256 = new Map<string, VendoredCartridgeRecord>();
{
  const rawList = Array.isArray((vendoredCartridgesIndex as { cartridges?: unknown })?.cartridges)
    ? (vendoredCartridgesIndex as { cartridges: VendoredCartridgeRecord[] }).cartridges
    : Array.isArray(vendoredCartridgesIndex)
      ? (vendoredCartridgesIndex as VendoredCartridgeRecord[])
      : [];
  for (const item of rawList) {
    if (item && typeof item.cartridgeId === "string" && item.cartridgeId.trim()) {
      vendoredCartridgesById.set(item.cartridgeId.trim(), item);
    }
    const sha = typeof item?.sha256 === "string" ? item.sha256.trim().toLowerCase() : "";
    if (sha && /^[0-9a-f]{64}$/.test(sha) && !vendoredCartridgesBySha256.has(sha)) {
      vendoredCartridgesBySha256.set(sha, item);
    }
  }
}

const ROM_SHA256_RE = /^[0-9a-f]{64}$/;
const ROM_CONTROL_RE = /[\u0000-\u001f\u007f]/;
const ROM_BRANCH_TAG_RE = /\/(?:blob|tree|raw)\/(?:main|master|refs\/heads|refs\/tags)(?:\/|$)/i;
const GITHUB_BLOB_PIN_RE = /^\/([^/]+)\/([^/]+)\/(?:blob|raw)\/([0-9a-f]{40})\/(.+)$/;
const RAW_GITHUB_PIN_RE = /^\/([^/]+)\/([^/]+)\/([0-9a-f]{40})\/(.+)$/;

function hasUnsafeRomPath(pathStr: string): boolean {
  if (!pathStr || ROM_CONTROL_RE.test(pathStr)) return true;
  if (pathStr.includes("\\") || pathStr.includes("//") || pathStr.includes("..") || /%2e/i.test(pathStr)) {
    return true;
  }
  let decoded = pathStr;
  for (let i = 0; i < 8 && decoded.includes("%"); i++) {
    try {
      const next = decodeURIComponent(decoded);
      if (next === decoded) break;
      decoded = next;
    } catch {
      return true;
    }
    if (
      ROM_CONTROL_RE.test(decoded) ||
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

export function derivePinnedRawRomUrl(rawUrl: unknown): string | null {
  if (typeof rawUrl !== "string" || ROM_CONTROL_RE.test(rawUrl)) return null;
  const trimmed = rawUrl.trim();
  if (!trimmed) return null;
  if (trimmed.includes("\\") || trimmed.includes("?") || trimmed.includes("#")) return null;
  const schemeIdx = trimmed.indexOf("://");
  if (schemeIdx < 0) return null;
  const pathStart = trimmed.indexOf("/", schemeIdx + 3);
  if (pathStart < 0) return null;
  const rawPath = trimmed.slice(pathStart);
  if (hasUnsafeRomPath(rawPath)) return null;
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:") return null;
  if (parsed.username || parsed.password) return null;
  if (parsed.port || parsed.search || parsed.hash) return null;
  if (parsed.hostname.endsWith(".")) return null;
  if (ROM_BRANCH_TAG_RE.test(parsed.pathname)) return null;
  if (hasUnsafeRomPath(parsed.pathname)) return null;

  const host = parsed.hostname.toLowerCase();
  if (host === "raw.githubusercontent.com") {
    const m = RAW_GITHUB_PIN_RE.exec(parsed.pathname);
    if (!m) return null;
    return `https://raw.githubusercontent.com/${m[1]}/${m[2]}/${m[3]}/${m[4]}`;
  }
  if (host === "github.com" || host === "www.github.com") {
    const m = GITHUB_BLOB_PIN_RE.exec(parsed.pathname);
    if (!m) return null;
    return `https://raw.githubusercontent.com/${m[1]}/${m[2]}/${m[3]}/${m[4]}`;
  }
  return null;
}

async function sha256HexBytes(bytes: Uint8Array): Promise<string> {
  const buf = new Uint8Array(bytes.byteLength);
  buf.set(bytes);
  const digest = await crypto.subtle.digest("SHA-256", buf);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

export const MAX_VERIFIED_ROM_BYTES = 16 * 1024 * 1024;
export const MAX_ROM_PROXY_BYTES = 32 * 1024 * 1024;

async function readBoundedBodyBytes(
  upstream: Response,
  maxBytes: number,
): Promise<{ ok: true; bytes: Uint8Array } | { ok: false; oversized: boolean }> {
  const contentLengthHeader = upstream.headers?.get?.("content-length");
  if (typeof contentLengthHeader === "string" && contentLengthHeader.trim() !== "") {
    const declared = Number(contentLengthHeader.trim());
    if (Number.isFinite(declared) && declared > maxBytes) {
      try {
        await upstream.body?.cancel?.();
      } catch {
        // Ignore cancel errors on oversized responses.
      }
      return { ok: false, oversized: true };
    }
  }

  if (upstream.body && typeof upstream.body.getReader === "function") {
    const reader = upstream.body.getReader();
    const chunks: Uint8Array[] = [];
    let totalBytes = 0;
    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        if (!value) continue;
        const chunk = value instanceof Uint8Array ? value : new Uint8Array(value);
        totalBytes += chunk.byteLength;
        if (totalBytes > maxBytes) {
          try {
            await reader.cancel();
          } catch {
            // Ignore reader cancel errors.
          }
          return { ok: false, oversized: true };
        }
        chunks.push(chunk);
      }
    } finally {
      try {
        reader.releaseLock();
      } catch {
        // Ignore releaseLock errors.
      }
    }
    const merged = new Uint8Array(totalBytes);
    let offset = 0;
    for (const chunk of chunks) {
      merged.set(chunk, offset);
      offset += chunk.byteLength;
    }
    return { ok: true, bytes: merged };
  }

  const ab = await upstream.arrayBuffer();
  if (ab.byteLength > maxBytes) {
    return { ok: false, oversized: true };
  }
  return { ok: true, bytes: new Uint8Array(ab) };
}

async function fetchPinnedEntryBytes(
  entry: VendoredCartridgeRecord,
  expectedSha: string,
  maxBytes: number,
  fetchImpl: typeof fetch,
): Promise<
  | { ok: true; bytes: Uint8Array; sha256: string }
  | { ok: false; noUrl?: boolean; shaMismatch?: boolean; oversized?: boolean }
> {
  const primaryRaw = derivePinnedRawRomUrl(entry.mirrored === true ? entry.vendorUrl : entry.upstreamUrl);
  const fallbackRaw = derivePinnedRawRomUrl(entry.mirrored === true ? entry.upstreamUrl : entry.vendorUrl);
  const candidates: string[] = [];
  if (primaryRaw) candidates.push(primaryRaw);
  if (fallbackRaw && fallbackRaw !== primaryRaw) candidates.push(fallbackRaw);

  if (candidates.length === 0) {
    return { ok: false, noUrl: true };
  }

  let sawShaMismatch = false;
  let sawOversized = false;
  for (const candidateUrl of candidates) {
    try {
      const upstream = await fetchImpl(candidateUrl, { method: "GET", redirect: "follow" });
      if (!upstream || !upstream.ok) {
        continue;
      }
      const readRes = await readBoundedBodyBytes(upstream, maxBytes);
      if (!readRes.ok) {
        if (readRes.oversized) sawOversized = true;
        continue;
      }
      const candidateSha = await sha256HexBytes(readRes.bytes);
      if (candidateSha !== expectedSha) {
        sawShaMismatch = true;
        continue;
      }
      return { ok: true, bytes: readRes.bytes, sha256: candidateSha };
    } catch {
      // Try next commit-pinned candidate if available.
    }
  }

  return { ok: false, shaMismatch: sawShaMismatch, oversized: sawOversized };
}

export async function fetchPinnedVendoredRomBytes(
  request: {
    cartridgeId?: string | null;
    cartridgeSha256?: string | null;
    appId?: string | null;
    systemId?: string | null;
    maxBytes?: number;
  },
  env?: { PACKAGES?: { get?: R2Bucket["get"]; put?: R2Bucket["put"] } | null } | null,
  fetchImpl: typeof fetch = fetch,
): Promise<Uint8Array | null> {
  if (!request || typeof request !== "object") return null;
  const maxBytes = request.maxBytes === undefined ? MAX_VERIFIED_ROM_BYTES : request.maxBytes;
  if (
    typeof maxBytes !== "number" ||
    !Number.isSafeInteger(maxBytes) ||
    maxBytes <= 0 ||
    maxBytes > MAX_ROM_PROXY_BYTES
  ) {
    return null;
  }

  const rawSha = typeof request.cartridgeSha256 === "string" ? request.cartridgeSha256.trim().toLowerCase() : "";
  if (rawSha && !ROM_SHA256_RE.test(rawSha)) {
    return null;
  }

  const rawCartId = typeof request.cartridgeId === "string" ? request.cartridgeId.trim() : "";
  const rawAppId = typeof request.appId === "string" ? request.appId.trim() : "";
  if (
    (rawCartId && (rawCartId.length > 256 || ROM_CONTROL_RE.test(rawCartId))) ||
    (rawAppId && (rawAppId.length > 256 || ROM_CONTROL_RE.test(rawAppId)))
  ) {
    return null;
  }

  let entry: VendoredCartridgeRecord | undefined;
  if (rawCartId) entry = vendoredCartridgesById.get(rawCartId);
  if (!entry && rawAppId) entry = vendoredCartridgesById.get(rawAppId);
  if (!entry && rawSha) entry = vendoredCartridgesBySha256.get(rawSha);

  let pinnedSha = rawSha;
  if (entry) {
    const entrySha = typeof entry.sha256 === "string" ? entry.sha256.trim().toLowerCase() : "";
    if (!ROM_SHA256_RE.test(entrySha)) return null;
    if (pinnedSha && pinnedSha !== entrySha) {
      return null;
    }
    pinnedSha = entrySha;
  }

  if (!pinnedSha) return null;

  const cacheKey = `cartridges/sha256/${pinnedSha}`;
  if (env?.PACKAGES && typeof env.PACKAGES.get === "function") {
    try {
      const cached = await env.PACKAGES.get(cacheKey);
      if (cached) {
        if (!Number.isSafeInteger(cached.size) || (cached.size > 0 && cached.size <= maxBytes)) {
          const ab = await cached.arrayBuffer();
          if (ab.byteLength > 0 && ab.byteLength <= maxBytes) {
            const cachedBytes = new Uint8Array(ab);
            const cachedSha = await sha256HexBytes(cachedBytes);
            if (cachedSha === pinnedSha) {
              return cachedBytes;
            }
          }
        }
      }
    } catch {
      // Fall through to commit-pinned upstream fetch.
    }
  }

  if (!entry) return null;

  const fetched = await fetchPinnedEntryBytes(entry, pinnedSha, maxBytes, fetchImpl);
  if (!fetched.ok) return null;

  if (env?.PACKAGES && typeof env.PACKAGES.put === "function") {
    try {
      await env.PACKAGES.put(cacheKey, fetched.bytes, {
        httpMetadata: { contentType: "application/octet-stream" },
        customMetadata: {
          sha256: pinnedSha,
          ...(typeof entry.cartridgeId === "string" ? { cartridgeId: entry.cartridgeId } : {}),
        },
      });
    } catch {
      // Best-effort cache write; verified bytes are still returned.
    }
  }

  return fetched.bytes;
}

export async function handleSystemRomProxy(request: Request, fetchImpl: typeof fetch = fetch): Promise<Response> {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("Method not allowed", { status: 405, headers: { Allow: "GET, HEAD" } });
  }
  const url = new URL(request.url);
  const rawId = url.searchParams.get("id");
  const id = typeof rawId === "string" ? rawId.trim() : "";
  if (!id || id.length > 256 || ROM_CONTROL_RE.test(id)) {
    return new Response("Missing or invalid cartridge id", {
      status: 400,
      headers: { "Content-Type": "text/plain; charset=utf-8", "X-Content-Type-Options": "nosniff" },
    });
  }

  const entry = vendoredCartridgesById.get(id);
  if (!entry) {
    return new Response("Cartridge not found", {
      status: 404,
      headers: { "Content-Type": "text/plain; charset=utf-8", "X-Content-Type-Options": "nosniff" },
    });
  }

  const expectedSha = typeof entry.sha256 === "string" ? entry.sha256.trim().toLowerCase() : "";
  if (!ROM_SHA256_RE.test(expectedSha)) {
    return new Response("Cartridge entry missing valid SHA-256 pin", {
      status: 502,
      headers: { "Content-Type": "text/plain; charset=utf-8", "X-Content-Type-Options": "nosniff" },
    });
  }

  const fetched = await fetchPinnedEntryBytes(entry, expectedSha, MAX_ROM_PROXY_BYTES, fetchImpl);
  if (!fetched.ok) {
    const errMsg = fetched.noUrl
      ? "Cartridge entry has no valid commit-pinned raw URL"
      : fetched.shaMismatch
        ? "ROM SHA-256 integrity mismatch"
        : fetched.oversized
          ? "Upstream ROM exceeds maximum allowed size"
          : "Upstream ROM fetch failed";
    return new Response(errMsg, {
      status: 502,
      headers: { "Content-Type": "text/plain; charset=utf-8", "X-Content-Type-Options": "nosniff" },
    });
  }

  const headers = new Headers({
    "Content-Type": "application/octet-stream",
    "X-Content-Type-Options": "nosniff",
    "X-Rom-Sha256": fetched.sha256,
    "Cache-Control": "public, max-age=86400",
    "Referrer-Policy": "no-referrer",
  });
  return new Response(request.method === "HEAD" ? null : fetched.bytes, { status: 200, headers });
}

// This route runs only after the Worker's Access checks. Send no
// assertion, cookies, or query string to the static asset binding.
export async function starterResponse(request: Request, assets: Fetcher): Promise<Response> {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("Method not allowed", { status: 405, headers: { Allow: "GET, HEAD" } });
  }
  const url = new URL(request.url);
  if (["/favicon.ico", "/try/super/favicon.ico", "/try/player/favicon.ico"].includes(url.pathname)) {
    return new Response(null, {
      status: 204,
      headers: {
        "cache-control": "public, max-age=86400",
        "referrer-policy": "no-referrer",
        "x-content-type-options": "nosniff",
      },
    });
  }

  if (url.pathname === "/try/system/rom") {
    return handleSystemRomProxy(request);
  }

  if (url.pathname === "/try/media/resize" || url.pathname.startsWith("/try/store/media/")) {
    return handleMediaResize(request, assets);
  }

  if (url.pathname === "/try/super/index.html" || url.pathname === "/try/player/index.html") {
    url.pathname = url.pathname.slice(0, -"index.html".length);
    return Response.redirect(url, 308);
  }
  if (
    [
      "/try",
      "/try/live",
      "/try/sprites",
      "/try/reach",
      "/try/haven",
      "/try/crew",
      "/try/signal",
      "/try/flight",
      "/try/peers",
      "/try/super",
      "/try/store",
      "/try/pages",
      "/try/community",
      "/try/graph",
      "/try/player",
      "/try/tables",
      "/try/realms",
      "/try/platforms",
      "/try/leaderboards",
      "/try/runtimes/v1",
      "/try/system",
      "/try/warehouse-sim",
    ].includes(url.pathname) ||
    /^\/try\/system\/[a-z0-9-]+(?:\/cart\/[a-z0-9-]+)?$/.test(url.pathname)
  ) {
    url.pathname += "/";
    return Response.redirect(url, 308);
  }
  const app = appPath(url);
  const catalogPath = app?.replace(/^\/try\/platforms\/\?id=/, "/try/runtimes/v1/?id=");
  const recordable =
    catalogPath && (!/^\/try\/(player|services|platforms|runtimes)\//.test(catalogPath) || launches.has(catalogPath));
  url.search = "";
  const store = url.pathname.startsWith("/try/store/");
  const superPage = url.pathname === "/try/super/" || url.pathname === "/try/super/index.html";
  const embedded =
    [
      "/try/",
      "/try/super/",
      "/try/live/",
      "/try/live/races/",
      "/try/live/races/index.html",
      "/try/sprites/",
      "/try/reach/",
      "/try/haven/",
      "/try/crew/",
      "/try/signal/",
      "/try/peers/",
      "/try/flight/",
      "/try/graph/",
      "/try/pages/",
      "/try/community/",
      "/try/player/",
      "/try/player/replays/",
      "/try/leaderboards/",
      "/try/tables/",
      "/try/realms/",
      "/try/warehouse-sim/",
    ].includes(url.pathname) ||
    [
      "/try/flight/recordings/",
      "/try/realms/expedition",
      "/try/realms/expedition.html",
      "/try/realms/hollow",
      "/try/realms/hollow.html",
    ].includes(url.pathname) ||
    url.pathname.startsWith("/try/services/") ||
    url.pathname.startsWith("/try/platforms/") ||
    url.pathname === "/try/runtimes/v1/" ||
    url.pathname.startsWith("/try/system/");
  const assetUrl = new URL(url);
  if (/^\/try\/system\/[a-z0-9-]+(?:\/cart\/[a-z0-9-]+)?\/$/.test(assetUrl.pathname)) {
    assetUrl.pathname = "/try/system/index.html";
  }
  const result = await assets.fetch(new Request(assetUrl, { method: request.method }));
  const headers = new Headers(result.headers);
  headers.set("Cache-Control", "private, no-store");
  headers.set("Referrer-Policy", "no-referrer");
  headers.set("X-Content-Type-Options", "nosniff");
  headers.set(
    "Content-Security-Policy",
    [
      "default-src 'none'",
      "script-src 'self' 'wasm-unsafe-eval'",
      "style-src 'self'",
      // Keep all game pages same-origin. Only an explicitly launched
      // multiplayer worker needs n0's HTTPS latency checks and relay sockets.
      ...([
        "/try/super/",
        "/try/player/",
        "/try/player/replays/",
        "/try/realms/",
        "/try/reach/",
        "/try/live/",
        "/try/sprites/",
        "/try/flight/",
      ].includes(url.pathname)
        ? ["worker-src 'self'"]
        : []),
      superPage
        ? "connect-src 'self' " + (url.protocol === "https:" ? "wss://" : "ws://") + url.host + "/api/super/world"
        : ["/try/player/club/iroh-worker.mjs", "/try/reach/iroh.mjs"].includes(url.pathname)
          ? "connect-src 'self' " +
            relayHosts.map((name: string) => "https://" + name + "/ping wss://" + name + "/relay").join(" ")
          : url.pathname === "/try/live/"
            ? "connect-src 'self' " + (url.protocol === "https:" ? "wss://" : "ws://") + url.host + "/try/live/ws"
            : // Only the user-initiated import worker can read external HTTPS
              // bytes. The editor, game, API clients and graph remain same-origin.
              url.pathname === "/try/sprites/url-reader.mjs"
              ? "connect-src https:"
              : url.pathname === "/try/reach/"
                ? "connect-src 'self' " + (url.protocol === "https:" ? "wss://" : "ws://") + url.host + "/try/reach/ws"
                : "connect-src 'self'",
      store
        ? "img-src 'self' https:"
        : superPage || url.pathname.startsWith("/try/pages/")
          ? "img-src 'self' data:"
          : "img-src 'self'",
      ...(store || superPage ? ["media-src 'self'"] : []),
      "form-action 'none'",
      "base-uri 'none'",
      store || superPage ? "frame-src 'self'" : "frame-src 'none'",
      embedded ? "frame-ancestors 'self'" : "frame-ancestors 'none'",
    ].join("; "),
  );
  // Static host MIME tables differ on .mjs across releases.
  if (result.ok && url.pathname.endsWith(".wasm")) headers.set("Content-Type", "application/wasm");
  if (result.ok && url.pathname.endsWith(".mjs")) headers.set("Content-Type", "text/javascript");
  const downloads: Record<string, string> = {
    "/try/flight.download": "Flight",
    "/try/driftline.download": "Driftline",
    "/try/hollow.download": "Bell-Hollow",
    "/try/everyday.download": "Everyday",
    "/try/midway.download": "Midway",
    "/try/cartridges.download": "Cartridges",
    "/try/tables.download": "Tables",
    "/try/haven.download": "Sky-Courier",
    "/try/signal.download": "Signal-Loom",
    "/try/crew.download": "Crew-Calls",
  };
  const name = downloads[url.pathname];
  if (result.ok && name) {
    headers.set("Content-Disposition", `attachment; filename="ID-${name}.html"`);
    headers.set("Content-Type", "application/octet-stream");
  }
  if (result.ok && url.pathname === "/try/offline-recovery-v1.zip") {
    headers.set("Content-Disposition", 'attachment; filename="ID-offline-recovery-v1.zip"');
    headers.set("Content-Type", "application/zip");
  }
  const response = new Response(result.body, { status: result.status, headers });
  if (
    recordable &&
    typeof HTMLRewriter !== "undefined" &&
    request.method === "GET" &&
    result.status === 200 &&
    headers.get("content-type")?.startsWith("text/html")
  ) {
    return new HTMLRewriter()
      .on("body", {
        element(el) {
          el.append('<script type="module" src="/try/community/visit.mjs"></script>', { html: true });
        },
      })
      .transform(response);
  }
  return response;
}

// Keep every original deep link and the normal home page. Inject links
// only into the hosted shell, never the standalone ID binary.
export function linkStarter(request: Request, response: Response): Response {
  if (
    request.method !== "GET" ||
    response.status !== 200 ||
    !["/", "/default-home"].includes(new URL(request.url).pathname) ||
    !response.headers.get("content-type")?.startsWith("text/html")
  )
    return response;
  const url = new URL(request.url);
  const rewriter = new HTMLRewriter();
  for (const id of ["apps-launcher", "mobile-page-nav", "zero-js-nav"]) {
    rewriter.on("nav#" + id, {
      element(nav) {
        const link = (href: string, text: string) => {
          const target = withTarget(href, url).replaceAll("&", "&amp;").replaceAll('"', "&quot;");
          return '<a href="' + target + '">' + text + "</a>";
        };
        const activity = hasOverride(url.searchParams) ? "" : link("/try/store/#activity", "Activity");
        nav.prepend(link("/try/store/", "App store") + activity + link("/try/", "Try ID apps"), { html: true });
      },
    });
  }
  return rewriter.transform(response);
}

const SAFE_MEDIA_SRC_RE = /^\/try\/store\/(?:screenshots|demos|cabinet-icons)\/[a-zA-Z0-9][a-zA-Z0-9._/-]{0,191}$/;
const SAFE_MEDIA_ID_RE = /^[a-z0-9][a-z0-9_-]{0,63}$/;
const RASTER_EXT_RE = /\.(png|webp|jpe?g|gif)$/i;

export function snapMediaTier(
  rawWidth: string | number | null,
  rawHeight: string | number | null = null,
): 32 | 64 | 128 | 256 {
  const w = Number(rawWidth);
  const h = Number(rawHeight);
  const target =
    Number.isFinite(w) && w > 0
      ? Number.isFinite(h) && h > 0
        ? Math.max(w, h)
        : w
      : Number.isFinite(h) && h > 0
        ? h
        : 128;
  if (target <= 32) return 32;
  if (target <= 64) return 64;
  if (target <= 128) return 128;
  return 256;
}

export function isSafeMediaResizeSrc(src: unknown): src is string {
  if (typeof src !== "string" || !src) return false;
  if (
    src.includes("..") ||
    src.includes("//") ||
    src.includes("\\") ||
    src.includes("%") ||
    src.includes("?") ||
    src.includes("#")
  ) {
    return false;
  }
  return SAFE_MEDIA_SRC_RE.test(src);
}

export async function handleMediaResize(request: Request, assets: Fetcher): Promise<Response> {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET, HEAD" } });
  }
  const url = new URL(request.url);
  const tier = snapMediaTier(url.searchParams.get("w"), url.searchParams.get("h"));
  const candidates: Array<{ path: string; preSized: boolean }> = [];
  const seenCandidates = new Set<string>();

  const pushCandidate = (candidate: string, preSized: boolean) => {
    if (candidate && !seenCandidates.has(candidate)) {
      seenCandidates.add(candidate);
      candidates.push({ path: candidate, preSized });
    }
  };

  if (url.pathname.startsWith("/try/store/media/")) {
    const id = url.pathname.slice("/try/store/media/".length).replace(/\/+$/, "");
    if (!SAFE_MEDIA_ID_RE.test(id)) {
      return Response.json({ error: "Invalid media app id." }, { status: 400 });
    }
    pushCandidate(`/try/store/cabinet-icons/${id}-${tier}.png`, true);
    pushCandidate(`/try/store/screenshots/${id}-${tier}.png`, true);
    pushCandidate(`/try/store/screenshots/${id}-${tier}.webp`, true);
    pushCandidate(`/try/store/screenshots/${id}.png`, false);
    pushCandidate(`/try/store/cabinet-icons/${id}.svg`, true);
  } else {
    const src = url.searchParams.get("src") ?? "";
    if (!isSafeMediaResizeSrc(src)) {
      return Response.json({ error: "Invalid media resize source path." }, { status: 400 });
    }
    const dot = src.lastIndexOf(".");
    const stem = dot > 0 ? src.slice(0, dot) : src;
    const ext = dot > 0 ? src.slice(dot) : "";
    const screenshotPrefix = "/try/store/screenshots/";
    const cabinetIconPrefix = "/try/store/cabinet-icons/";
    if (src.startsWith(screenshotPrefix)) {
      const stemId = stem.slice(screenshotPrefix.length);
      if (SAFE_MEDIA_ID_RE.test(stemId)) {
        pushCandidate(`/try/store/cabinet-icons/${stemId}-${tier}.png`, true);
      }
    } else if (src.startsWith(cabinetIconPrefix)) {
      const stemId = stem.slice(cabinetIconPrefix.length);
      if (SAFE_MEDIA_ID_RE.test(stemId)) {
        pushCandidate(`/try/store/cabinet-icons/${stemId}-${tier}.png`, true);
      }
    }
    if (RASTER_EXT_RE.test(src)) {
      pushCandidate(`${stem}-${tier}${ext}`, true);
      if (ext.toLowerCase() !== ".webp") pushCandidate(`${stem}-${tier}.webp`, true);
    }
    pushCandidate(src, false);
  }

  for (const { path, preSized } of candidates) {
    const targetUrl = new URL(path, url.origin);
    const isRaster = RASTER_EXT_RE.test(path);
    const reqInit: RequestInit & { cf?: Record<string, unknown> } = { method: request.method };
    if (isRaster && !preSized) {
      reqInit.cf = { image: { width: tier, height: tier, fit: "cover" } };
    }
    const res = await assets.fetch(new Request(targetUrl, reqInit));
    if (res.ok) {
      const headers = new Headers(res.headers);
      headers.set("Cache-Control", "public, max-age=86400, immutable");
      headers.set("X-Content-Type-Options", "nosniff");
      headers.set("Referrer-Policy", "no-referrer");
      headers.set("X-Media-Tier", String(tier));
      if (path.toLowerCase().endsWith(".svg") || headers.get("content-type")?.toLowerCase().includes("svg")) {
        headers.set("Content-Security-Policy", "default-src 'none'; sandbox");
      }
      return new Response(res.body, { status: res.status, statusText: res.statusText, headers });
    }
    try {
      await res.body?.cancel();
    } catch {}
  }
  return new Response("Not Found", {
    status: 404,
    headers: { "Cache-Control": "public, max-age=60", "X-Content-Type-Options": "nosniff" },
  });
}
