import { validatorResponse, validatorsPath } from "./validator-archive.mjs";
import { path as livePath, routeLive, serveLive } from "./live-room.mjs";
import { path as reachPath, routeReach, serveReach } from "./reach.mjs";
import { routeHaven, serveHaven } from "./haven.mjs";
import { progressPath, progressInternal, routeProgress, serveProgress } from "./progress.mjs";
import { routeSaves, savePath, saveInternal, serveSaves, sweepSaves } from "./save-objects.mjs";
import { runsInternal, runsPath, routeRuns, serveRuns, sweepRuns } from "./runs.mjs";
import { sessionPath, saveActor, saveSession } from "./save-session.mjs";
import {
  evidencePath,
  evidenceResponse,
  keysPath,
  playerKeysPath,
  replayRoutes,
  runEnvironment,
  type runServices,
} from "./run-evidence.mjs";
import { leagueResponse } from "./league.mjs";
import { gardenResponse, gardenShard } from "./garden.mjs";
import { routeRealm, serveRealm } from "./realms.mjs";
import { pagesPath, pagesResponse } from "./pages.mjs";
import { accountBadge, peoplePath, peopleResponse } from "./people.mjs";
import { circleResponse } from "./circles.mjs";
import { kenneyThumbnail } from "../graph/kenney/worker.mjs";
import { graphResponse } from "./graph.mjs";
import { chatPath, chatInternal, routeChat, serveChat, notifyChat, closeReader } from "./chat-stream.mjs";
import { roomPath, roomResponse } from "./room-directory.mjs";
import { pairRelayPath, pairRelayInternal, routePairRelay, servePairRelay } from "./pair-relay.mjs";
import {
  privateStreamPath,
  privateStreamInternal,
  privateStreamNotifyInternal,
  privateStreamRevokeInternal,
  routePrivateStream,
  servePrivateStream,
  deliverPrivateNotice,
  revokePrivateStream,
  revokePrivateSessions,
  notifyPrivateActors,
} from "./private-stream.mjs";
import { hasOverride, withTarget } from "../community/target.mjs";
import { androidPresenters, validClientId } from "./google.mjs";
import { accountSignInAllowed } from "./account-login-policy.mjs";
import { PublisherAccounts } from "./identity.mjs";
import { mailPanelScript } from "./mail/panel.mjs";
import { reviewedGrants } from "./mail/grants.mjs";
import { catalogNotifications, notificationPath, routeNotifications } from "./mail/notifications.mjs";
import { catalogMail, mailReceiptPath } from "./mail/catalog.mjs";
import { primaryMaintenance, primaryMaintenancePath, scheduledPrimary } from "./namespace-maintenance.mjs";
import { internalPrimary, operatorClaim } from "./namespace-registry.mjs";
import { checkWeightRequest, readPublishedWeights, weightsPath, weightVersion } from "./namespace-weights.mjs";
import { fetchPinnedVendoredRomBytes, starterResponse } from "./starter";
import {
  atlasSearchResponse,
  authenticateStoreToken,
  semanticSearchResponse,
  storeCatalog,
  storeResponse,
} from "./store.mjs";
import { createLiveCompileService } from "./compile-service.mjs";
import { decodeBase64 } from "./source-compile.mjs";
import { codepointOrder, unpack } from "../graph/pack.mjs";
import {
  PROVENANCE_RELATIONS,
  PROVENANCE_SCHEMAS,
  SHA40_RE,
  canonicalJsonBytes,
  createProvenanceBuilder,
  ingestProvenanceGraph,
  parseSpdxTokens,
} from "./provenance-graph.mjs";
import { sweepPackages } from "./r2.mjs";

import { superRequest } from "../super/world.mjs";
import { consumeQueueBatch, createDefaultQueueHandlers } from "./queues.mjs";
import { PROBE, isProbe, recordProbe } from "./queue-probe.mjs";
import { ensureRunsPublicD1, verifyServerRun } from "./runs.mjs";
import {
  findWatchDescriptor,
  listWatchDescriptors,
  listWatchPatterns,
  resolveWatchDescriptor,
} from "../platforms/vm-watch.mjs";

const deployProvenancePath = "/try/provenance/deploy";
const DEPLOY_PROVENANCE_PACK_ASSET = "/try/provenance/deploy.pack";
const DEPLOY_PROVENANCE_MAX_BYTES = 4 * 1024 * 1024;
const rocOpsProvenancePath = "/try/provenance/roc-ops";
const ROC_OPS_PROVENANCE_ASSET = "/roc-provenance-graph-ops.json";
const packagedProvenancePath = "/packaged-provenance.json";
const ROC_OPS_PROVENANCE_SCHEMA = "id.roc.graph-ops/v1";
const ROC_OPS_RECORD_SCHEMA = "id.roc.graph-ops-record/v1";
const ROC_OPS_PROVENANCE_MAX_BYTES = 8 * 1024 * 1024;
const ROC_OPS_VALID_OPS = new Set(["node", "ref", "link", "property", "file"]);
const ramWatchPath = "/try/ram-watch";

const RAM_WATCH_HEADERS = {
  "cache-control": "public, max-age=300",
  "x-content-type-options": "nosniff",
  "access-control-allow-origin": "*",
};
const RAM_WATCH_SYSTEM_RE = /^[a-z0-9][a-z0-9_-]{0,63}$/;
const RAM_WATCH_SHA256_RE = /^[0-9a-f]{64}$/i;
const RAM_WATCH_ALLOWED_PARAMS = new Set(["systemId", "cartridgeSha256", "cartridgeId"]);

function ramWatchJson(data: unknown, status = 200, method = "GET", extraHeaders?: Record<string, string>): Response {
  const headers = extraHeaders ? { ...RAM_WATCH_HEADERS, ...extraHeaders } : RAM_WATCH_HEADERS;
  if (method === "HEAD") {
    return new Response(null, { status, headers: { ...headers, "content-type": "application/json; charset=utf-8" } });
  }
  return Response.json(data, { status, headers });
}

function isSafeWatchParamId(value: string): boolean {
  if (!value || value.length > 160) return false;
  if (value.includes("..") || value.includes("\\") || value.includes("\0")) return false;
  for (let i = 0; i < value.length; i++) {
    const code = value.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) return false;
  }
  return true;
}

export function ramWatchResponse(request: Request): Response {
  const method = request.method.toUpperCase();
  if (method !== "GET" && method !== "HEAD") {
    return ramWatchJson({ error: "Use GET or HEAD." }, 405, method, { allow: "GET, HEAD" });
  }
  const url = new URL(request.url);
  const pathname = url.pathname;

  if (pathname === ramWatchPath || pathname === ramWatchPath + "/") {
    const seen = new Set<string>();
    for (const key of url.searchParams.keys()) {
      if (!RAM_WATCH_ALLOWED_PARAMS.has(key)) {
        return ramWatchJson({ error: `Unknown query parameter "${key}".` }, 400, method);
      }
      if (seen.has(key)) {
        return ramWatchJson({ error: `Duplicate query parameter "${key}".` }, 400, method);
      }
      seen.add(key);
    }

    const rawSystemId = url.searchParams.get("systemId");
    const rawSha = url.searchParams.get("cartridgeSha256");
    const rawCartId = url.searchParams.get("cartridgeId");

    let systemId: string | undefined;
    if (rawSystemId !== null) {
      if (!RAM_WATCH_SYSTEM_RE.test(rawSystemId)) {
        return ramWatchJson({ error: "Invalid systemId." }, 400, method);
      }
      systemId = rawSystemId;
    }

    let cartridgeSha256: string | undefined;
    if (rawSha !== null) {
      if (!RAM_WATCH_SHA256_RE.test(rawSha)) {
        return ramWatchJson({ error: "Invalid cartridgeSha256." }, 400, method);
      }
      cartridgeSha256 = rawSha.toLowerCase();
    }

    let cartridgeId: string | undefined;
    if (rawCartId !== null) {
      if (!isSafeWatchParamId(rawCartId)) {
        return ramWatchJson({ error: "Invalid cartridgeId." }, 400, method);
      }
      cartridgeId = rawCartId;
    }

    let patterns = listWatchPatterns();
    let descriptors = listWatchDescriptors();
    if (systemId) {
      patterns = patterns.filter(
        (p) => p.systemId === systemId || (Array.isArray(p.systemIds) && p.systemIds.includes(systemId)),
      );
      descriptors = descriptors.filter((d) => d.systemId === systemId);
    }
    if (cartridgeSha256) {
      descriptors = descriptors.filter((d) => d.cartridgeSha256 === cartridgeSha256);
    }
    if (cartridgeId) {
      descriptors = descriptors.filter((d) => d.cartridgeId === cartridgeId);
    }

    const hasLookup = Boolean(systemId || cartridgeSha256 || cartridgeId);
    const match = hasLookup ? findWatchDescriptor({ systemId, cartridgeSha256, cartridgeId }) : null;

    return ramWatchJson(
      {
        schema: "id.vm-watch/v1",
        patternCount: patterns.length,
        descriptorCount: descriptors.length,
        patterns,
        descriptors,
        ...(hasLookup ? { found: Boolean(match), match, descriptor: match } : {}),
      },
      200,
      method,
    );
  }

  if (pathname.startsWith(ramWatchPath + "/")) {
    if (url.search && url.search.length > 0) {
      return ramWatchJson({ error: "Query parameters are not allowed on descriptor lookups." }, 400, method);
    }
    const rawId = pathname.slice(ramWatchPath.length + 1);
    let decodedId: string;
    try {
      decodedId = decodeURIComponent(rawId);
    } catch {
      return ramWatchJson({ error: "Malformed descriptor ID." }, 400, method);
    }
    if (!isSafeWatchParamId(decodedId) || decodedId.startsWith("/") || decodedId.endsWith("/")) {
      return ramWatchJson({ error: "Invalid descriptor ID." }, 400, method);
    }
    try {
      const descriptor = resolveWatchDescriptor(decodedId);
      return ramWatchJson({ schema: "id.vm-watch/v1", descriptor }, 200, method);
    } catch {
      return ramWatchJson({ error: "Watch descriptor not found." }, 404, method);
    }
  }

  return ramWatchJson({ error: "Not found." }, 404, method);
}

function appendManifestSrcCsp(policy: string): string {
  if (!policy) return policy;
  if (/(?:^|;)\s*manifest-src(?:\s|;|$)/i.test(policy)) return policy;
  const trimmed = policy.replace(/[\s;]+$/, "");
  if (!trimmed) return policy;
  return trimmed + "; manifest-src 'self'";
}

function hasManifestNone(policy: string | null): boolean {
  if (!policy) return false;
  return /(?:^|;)\s*manifest-src\s+'none'\s*(?:;|$)/i.test(policy);
}

interface QueueLike<T = unknown> {
  send(message: T, options?: { contentType?: string; delaySeconds?: number }): Promise<void>;
  sendBatch(messages: Iterable<{ body: T; contentType?: string; delaySeconds?: number }>): Promise<void>;
}

interface Env {
  MAIL_RECEIPT_TOKEN?: string;
  MAIL_PM_READER_TOKEN?: string;
  MAIL_NOTIFICATION_GRANTS?: string;
  PRIMARY_NAMESPACE_MIGRATION?: string;
  SUPER_WORLD?: DurableObjectNamespace;
  STORE: DurableObjectNamespace;
  PACKAGES: R2Bucket;
  GRAPH: D1Database;
  GRAPH_HISTORY?: string;
  GRAPH_BLOBS: R2Bucket;
  STARTER: Fetcher;
  VERSION?: string;
  RUN_ISSUER_ORIGIN?: string;
  ROOM_DIRECTORY_ORIGINS?: string;
  RUN_SERVICES?: ReturnType<typeof runServices>;
  VM_CORE_MODULES?: Record<string, WebAssembly.Module>;
  GOOGLE_CLIENT_ID?: string;
  GOOGLE_ANDROID_CLIENT_ID?: string;
  SUPER_JOBS?: QueueLike;
  SUPER_JOBS_DLQ?: QueueLike;
  ASSET_CDN_BASE_URL?: string;
  R2_SIGNED_URL_SECRET?: string;
  SUPER_ADMIN_EMAILS?: string;
  AI?: { run(model: string, input: { text: string[] }): Promise<{ data?: number[][] }> };
  PM_SEARCH_DOOR_SVC?: Fetcher;
  ATLAS_DOOR_URL?: string;
  ATLAS_DOOR_TOKEN?: string;
  COMPILE_BUILDER_PUBLIC_KEY?: string;
  COMPILE_BUILDER_ISOLATE?: string;
  COMPILE_SERVICE_SVC?: Fetcher;
  COMPILE_SERVICE_URL?: string;
  COMPILE_SERVICE_TOKEN?: string;
  DEPLOY_PROVENANCE_TOKEN?: string;
}

const R2_CDN_MANIFEST_VERSION = "id.r2-cdn/v1";
const R2_SIGNED_MAX_TTL_SECONDS = 3600;
const R2_SIGNED_BINDING_VERSION = "id.r2-signed/v1";
const R2_SIGNED_PREFIX = "/try/r2/signed/";
const R2_PUBLIC_RUN_PREFIX = "/try/r2/public/run/";
const R2_MANIFEST_PATH = "/try/r2/manifest";
const R2_ALLOWED_KINDS = new Set(["blob", "package", "run"]);
const R2_KEY_PATTERNS: Record<string, RegExp[]> = {
  blob: [
    /^public\/v1\/content\/raw-blake3-256\.[a-f0-9]{64}$/,
    /^public\/v1\/[a-f0-9]{64}$/,
    /^public\/v1\/mp-[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/,
    /^launchpad-private\/v1\/[a-zA-Z0-9_-]{8,128}\/[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/,
    /^launchpad-private\/v1\/[a-zA-Z0-9_-]{8,128}\/chunks\/[a-zA-Z0-9_-]{8,128}$/,
  ],
  package: [/^launchpad\/v1\/[a-zA-Z0-9_-]{8,128}$/],
  run: [/^runs\/v1\/[a-zA-Z0-9_-]{8,128}\/[a-zA-Z0-9_-]{8,128}\/b-\d{1,12}-[a-f0-9]{16}\.json$/],
};
const r2Utf8 = new TextEncoder();

function hasLoneSurrogate(value: string): boolean {
  for (let i = 0; i < value.length; i++) {
    const code = value.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = i + 1 < value.length ? value.charCodeAt(i + 1) : 0;
      if (next < 0xdc00 || next > 0xdfff) return true;
      i++;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      return true;
    }
  }
  return false;
}

function isConfiguredSecret(secret: unknown): secret is string {
  return (
    typeof secret === "string" &&
    secret.length > 0 &&
    !/\p{Cc}/u.test(secret) &&
    !hasLoneSurrogate(secret) &&
    /[^\s\p{Cf}\p{Cc}\p{Default_Ignorable_Code_Point}\u2800]/u.test(secret)
  );
}

function isR2DevHost(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/\.+$/, "");
  return host === "r2.dev" || host.endsWith(".r2.dev");
}

function r2Hex(bytes: ArrayBuffer | Uint8Array): string {
  const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  return Array.from(view, (b) => b.toString(16).padStart(2, "0")).join("");
}

function r2HexToBytes(hex: string): Uint8Array | null {
  if (!/^[a-f0-9]+$/.test(hex) || hex.length % 2 !== 0) return null;
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) {
    out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

function r2TimingSafeEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length || a.length === 0) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a[i] ^ b[i];
  return diff === 0;
}

async function r2HmacSha256(secret: string, message: string): Promise<Uint8Array> {
  const key = await crypto.subtle.importKey("raw", r2Utf8.encode(secret), { name: "HMAC", hash: "SHA-256" }, false, [
    "sign",
  ]);
  return new Uint8Array(await crypto.subtle.sign("HMAC", key, r2Utf8.encode(message)));
}

function r2Error(status: number, code: string, message: string): Error & { status: number; code: string } {
  return Object.assign(new Error(message), { status, code });
}

export function validateR2ObjectKey(kind: string, key: string): { kind: string; key: string } {
  if (typeof kind !== "string" || !R2_ALLOWED_KINDS.has(kind)) {
    throw r2Error(400, "invalid_kind", `Unsupported R2 object kind: ${String(kind)}.`);
  }
  if (
    typeof key !== "string" ||
    key.length === 0 ||
    key.length > 256 ||
    key.startsWith("/") ||
    key.endsWith("/") ||
    key.includes("//") ||
    key.includes("\\") ||
    key.includes("%") ||
    /[\u0000-\u001f\u007f]/.test(key)
  ) {
    throw r2Error(400, "invalid_path", "Invalid R2 object key.");
  }
  const segments = key.split("/");
  if (segments.some((s) => s === "" || s === "." || s === "..")) {
    throw r2Error(400, "invalid_path", "Path traversal is not permitted in R2 keys.");
  }
  const patterns = R2_KEY_PATTERNS[kind];
  if (!patterns.some((re) => re.test(key))) {
    throw r2Error(400, "invalid_path", `R2 key does not match allowed prefix for kind "${kind}".`);
  }
  return { kind, key };
}

function normalizeCdnBaseUrl(raw: string | undefined | null): string | null {
  if (raw === undefined || raw === null || String(raw).trim() === "") return null;
  const trimmed = String(raw).trim();
  if (/[\u0000-\u001f\u007f\\]/.test(trimmed) || trimmed.includes("?") || trimmed.includes("#")) {
    throw r2Error(
      500,
      "invalid_cdn_base_url",
      "ASSET_CDN_BASE_URL must not contain query, fragment, backslash, or control characters.",
    );
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw r2Error(500, "invalid_cdn_base_url", "ASSET_CDN_BASE_URL is not a valid URL.");
  }
  if (parsed.protocol !== "https:") {
    throw r2Error(500, "invalid_cdn_base_url", "ASSET_CDN_BASE_URL must use https:.");
  }
  if (parsed.username || parsed.password) {
    throw r2Error(500, "invalid_cdn_base_url", "ASSET_CDN_BASE_URL must not contain credentials.");
  }
  if (parsed.search || parsed.hash) {
    throw r2Error(500, "invalid_cdn_base_url", "ASSET_CDN_BASE_URL must not contain query or fragment.");
  }
  if (isR2DevHost(parsed.hostname)) {
    throw r2Error(500, "r2_dev_forbidden", "r2.dev URLs are forbidden in production; configure a custom domain.");
  }
  return parsed.origin + parsed.pathname.replace(/\/+$/, "");
}

export function r2CacheHeaders(opts: {
  visibility: "public" | "private";
  immutable?: boolean;
  contentId?: string;
  contentType?: string;
  filename?: string;
}): Record<string, string> {
  const headers: Record<string, string> = {
    "x-content-type-options": "nosniff",
  };
  if (opts.contentType) headers["content-type"] = opts.contentType;
  if (opts.filename) {
    const cleaned = opts.filename
      .replace(/(?:[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff])/g, "_")
      .replace(/[\u0000-\u001f\u007f-\u009f"\\]/g, "_");
    const asciiFallback = cleaned.replace(/[^\x20-\x21\x23-\x5b\x5d-\x7e]/g, "_");
    if (cleaned !== asciiFallback) {
      const encoded = encodeURIComponent(cleaned).replace(
        /['()*]/g,
        (ch) => `%${ch.charCodeAt(0).toString(16).toUpperCase().padStart(2, "0")}`,
      );
      headers["content-disposition"] = `attachment; filename="${asciiFallback}"; filename*=UTF-8''${encoded}`;
    } else {
      headers["content-disposition"] = `attachment; filename="${asciiFallback}"`;
    }
  }
  if (opts.visibility === "public" && opts.immutable && opts.contentId) {
    headers["cache-control"] = "public, max-age=31536000, immutable";
    headers.etag = `"${opts.contentId.replace(/"/g, "")}"`;
    headers["access-control-allow-origin"] = "*";
  } else if (opts.visibility === "public") {
    headers["cache-control"] = "public, max-age=300, stale-while-revalidate=86400";
    if (opts.contentId) headers.etag = `"${opts.contentId.replace(/"/g, "")}"`;
  } else {
    headers["cache-control"] = "private, no-store";
    headers["content-security-policy"] = "default-src 'none'; sandbox";
    headers["referrer-policy"] = "no-referrer";
  }
  return headers;
}

export async function mintSignedR2Url(opts: {
  baseUrl?: string | null;
  kind: string;
  key: string;
  secret: string;
  ttlSeconds?: number;
  nowSeconds?: number;
}): Promise<{ url: string; exp: number; sig: string; kind: string; key: string }> {
  const secret = opts?.secret;
  if (!isConfiguredSecret(secret)) {
    throw r2Error(503, "signed_urls_unconfigured", "R2_SIGNED_URL_SECRET is not configured.");
  }
  const { kind, key } = validateR2ObjectKey(opts.kind, opts.key);
  const ttlRaw = opts.ttlSeconds === undefined ? 300 : opts.ttlSeconds;
  if (
    typeof ttlRaw !== "number" ||
    !Number.isFinite(ttlRaw) ||
    !Number.isInteger(ttlRaw) ||
    ttlRaw < 1 ||
    ttlRaw > R2_SIGNED_MAX_TTL_SECONDS
  ) {
    throw r2Error(400, "invalid_ttl", `ttlSeconds must be an integer between 1 and ${R2_SIGNED_MAX_TTL_SECONDS}.`);
  }
  const nowRaw = opts.nowSeconds === undefined ? Math.floor(Date.now() / 1000) : opts.nowSeconds;
  if (typeof nowRaw !== "number" || !Number.isFinite(nowRaw) || nowRaw < 0) {
    throw r2Error(400, "invalid_now", "nowSeconds must be a non-negative finite number.");
  }
  const exp = Math.floor(nowRaw) + ttlRaw;
  if (!Number.isSafeInteger(exp) || exp < 1 || exp > 999_999_999_999) {
    throw r2Error(400, "invalid_now", "nowSeconds + ttlSeconds must fit within 12-digit Unix seconds.");
  }
  const sigBytes = await r2HmacSha256(secret, `${R2_SIGNED_BINDING_VERSION}|${kind}|${key}|${exp}`);
  const sig = r2Hex(sigBytes);
  const encodedKey = key.split("/").map(encodeURIComponent).join("/");
  const relPath = `${R2_SIGNED_PREFIX}${encodeURIComponent(kind)}/${encodedKey}?exp=${exp}&sig=${sig}`;
  let url = relPath;
  if (opts.baseUrl !== undefined && opts.baseUrl !== null) {
    if (typeof opts.baseUrl !== "string") {
      throw r2Error(500, "invalid_cdn_base_url", "baseUrl must be a string.");
    }
    const trimmedBase = opts.baseUrl.trim();
    if (trimmedBase !== "") {
      if (trimmedBase.startsWith("/")) {
        if (
          trimmedBase.startsWith("//") ||
          trimmedBase.includes("\\") ||
          trimmedBase.includes("?") ||
          trimmedBase.includes("#") ||
          /[\u0000-\u001f\u007f]/.test(trimmedBase)
        ) {
          throw r2Error(500, "invalid_cdn_base_url", "Relative baseUrl must be a clean single-origin path.");
        }
        url = trimmedBase.replace(/\/+$/, "") + relPath;
      } else {
        const originBase = normalizeCdnBaseUrl(trimmedBase);
        url = `${originBase}${relPath}`;
      }
    }
  }
  return { url, exp, sig, kind, key };
}

function rawPathnameFromUrl(rawUrl: string): string {
  const hashIdx = rawUrl.indexOf("#");
  const noHash = hashIdx === -1 ? rawUrl : rawUrl.slice(0, hashIdx);
  const qIdx = noHash.indexOf("?");
  const noQuery = qIdx === -1 ? noHash : noHash.slice(0, qIdx);
  const schemeEnd = noQuery.indexOf("://");
  const pathStart = schemeEnd === -1 ? -1 : noQuery.indexOf("/", schemeEnd + 3);
  return pathStart === -1 ? "/" : noQuery.slice(pathStart);
}

export async function verifySignedR2Request(
  request: Request,
  secret: string | undefined,
  nowSeconds: number = Math.floor(Date.now() / 1000),
): Promise<{ ok: true; kind: string; key: string; exp: number } | { ok: false; status: number; error: string }> {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return { ok: false, status: 405, error: "method_not_allowed" };
  }
  if (!isConfiguredSecret(secret)) {
    return { ok: false, status: 503, error: "signed_urls_unconfigured" };
  }
  if (
    typeof nowSeconds !== "number" ||
    !Number.isFinite(nowSeconds) ||
    nowSeconds < 0 ||
    nowSeconds > 999_999_999_999
  ) {
    return { ok: false, status: 400, error: "invalid_now" };
  }
  const rawPath = rawPathnameFromUrl(request.url);
  if (
    !rawPath.startsWith(R2_SIGNED_PREFIX) ||
    rawPath.includes("\\") ||
    rawPath.includes("//") ||
    rawPath.includes("\0") ||
    rawPath.includes("%") ||
    /(?:^|\/)\.\.?(?:\/|$)/.test(rawPath)
  ) {
    return { ok: false, status: 400, error: "invalid_path" };
  }
  const rest = rawPath.slice(R2_SIGNED_PREFIX.length);
  const firstSlash = rest.indexOf("/");
  if (firstSlash <= 0 || firstSlash === rest.length - 1) {
    return { ok: false, status: 400, error: "invalid_path" };
  }
  let kind: string;
  let key: string;
  try {
    kind = decodeURIComponent(rest.slice(0, firstSlash));
    key = rest
      .slice(firstSlash + 1)
      .split("/")
      .map(decodeURIComponent)
      .join("/");
  } catch {
    return { ok: false, status: 400, error: "invalid_path" };
  }
  try {
    validateR2ObjectKey(kind, key);
  } catch {
    return { ok: false, status: 400, error: "invalid_path" };
  }
  const url = new URL(request.url);
  const paramKeys = [...url.searchParams.keys()];
  if (
    paramKeys.length !== 2 ||
    url.searchParams.getAll("exp").length !== 1 ||
    url.searchParams.getAll("sig").length !== 1
  ) {
    return { ok: false, status: 403, error: "invalid_signature" };
  }
  const expRaw = url.searchParams.get("exp") ?? "";
  const sigRaw = url.searchParams.get("sig") ?? "";
  if (!/^[1-9]\d{0,11}$/.test(expRaw) || !/^[a-f0-9]{64}$/.test(sigRaw)) {
    return { ok: false, status: 403, error: "invalid_signature" };
  }
  const exp = Number(expRaw);
  const sigBytes = r2HexToBytes(sigRaw);
  if (!Number.isSafeInteger(exp) || !sigBytes || sigBytes.length !== 32) {
    return { ok: false, status: 403, error: "invalid_signature" };
  }
  const expected = await r2HmacSha256(secret, `${R2_SIGNED_BINDING_VERSION}|${kind}|${key}|${exp}`);
  if (!r2TimingSafeEqual(sigBytes, expected)) {
    return { ok: false, status: 403, error: "invalid_signature" };
  }
  const now = Math.floor(nowSeconds);
  if (now > exp) {
    return { ok: false, status: 410, error: "url_expired" };
  }
  if (exp - now > R2_SIGNED_MAX_TTL_SECONDS) {
    return { ok: false, status: 403, error: "ttl_exceeded" };
  }
  return { ok: true, kind, key, exp };
}

export function buildR2CdnManifest(env: Partial<Env> = {}) {
  const cdnBaseUrl = normalizeCdnBaseUrl(env?.ASSET_CDN_BASE_URL);
  return {
    version: R2_CDN_MANIFEST_VERSION,
    r2DevAllowed: false,
    cdnBaseUrl,
    customDomainConfigured: Boolean(cdnBaseUrl),
    signedUrlsConfigured: isConfiguredSecret(env?.R2_SIGNED_URL_SECRET),
    maxSignedUrlTtlSeconds: R2_SIGNED_MAX_TTL_SECONDS,
    cachePolicies: {
      immutablePublic: "public, max-age=31536000, immutable",
      publicRunDigest: "public, max-age=300, must-revalidate",
      privateBlob: "private, no-store",
      manifest: "public, max-age=300, stale-while-revalidate=86400",
    },
    routes: {
      manifest: R2_MANIFEST_PATH,
      signed: `${R2_SIGNED_PREFIX}<kind>/<key>`,
      publicRunDigest: `${R2_PUBLIC_RUN_PREFIX}<id>?digest=<64hex>`,
    },
  };
}

function ifNoneMatchHit(header: string | null, etag: string): boolean {
  if (!header) return false;
  return header
    .split(",")
    .map((tag) => tag.trim())
    .some((tag) => tag === "*" || tag === etag || tag === `W/${etag}`);
}

const deployProvUtf8Dec = new TextDecoder("utf-8");

function deployProvenanceTokenEqual(provided: string, expected: string): boolean {
  const a = r2Utf8.encode(provided);
  const b = r2Utf8.encode(expected);
  if (b.length === 0) return false;
  const len = Math.max(a.length, b.length);
  let diff = a.length ^ b.length;
  for (let i = 0; i < len; i++) {
    diff |= (a[i] ?? 0) ^ (b[i] ?? 0);
  }
  return diff === 0;
}

function decodeD1BlobJson(data: unknown): any {
  if (data === null || data === undefined) return null;
  let text: string;
  if (typeof data === "string") {
    text = data;
  } else if (data instanceof Uint8Array) {
    text = deployProvUtf8Dec.decode(data);
  } else if (data instanceof ArrayBuffer) {
    text = deployProvUtf8Dec.decode(new Uint8Array(data));
  } else if (ArrayBuffer.isView(data)) {
    text = deployProvUtf8Dec.decode(new Uint8Array(data.buffer, data.byteOffset, data.byteLength));
  } else if (Array.isArray(data)) {
    text = deployProvUtf8Dec.decode(Uint8Array.from(data));
  } else {
    return null;
  }
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

function inspectDeployProvenancePack(packBytes: Uint8Array): {
  commitSha: string;
  deployRecord: Record<string, unknown>;
  gitCommit: Record<string, unknown>;
} {
  let unpacked: { objects: Map<string, any>; blobs: Map<string, Uint8Array> };
  try {
    unpacked = unpack(packBytes);
  } catch (err: any) {
    throw r2Error(400, "invalid_pack", err?.message || "Invalid id.graph-pack/v2 payload.");
  }
  let deployRecord: any = null;
  let gitCommit: any = null;
  for (const obj of unpacked.objects.values()) {
    if (obj?.kind !== "file") continue;
    if (obj.label === PROVENANCE_SCHEMAS.DEPLOY_RECORD && obj.hash) {
      const parsed = decodeD1BlobJson(unpacked.blobs.get(obj.hash));
      if (parsed && typeof parsed === "object") deployRecord = parsed;
    } else if (obj.label === PROVENANCE_SCHEMAS.GIT_COMMIT && obj.hash) {
      const parsed = decodeD1BlobJson(unpacked.blobs.get(obj.hash));
      if (parsed && typeof parsed === "object") gitCommit = parsed;
    }
  }
  const deploySha = typeof deployRecord?.commitSha === "string" ? deployRecord.commitSha.trim() : "";
  const commitObjSha = typeof gitCommit?.sha === "string" ? gitCommit.sha.trim() : "";
  if (!SHA40_RE.test(deploySha)) {
    throw r2Error(400, "invalid_deploy_record", "Pack must contain a valid DeployRecord with a 40-hex commitSha.");
  }
  if (!SHA40_RE.test(commitObjSha) || commitObjSha !== deploySha) {
    throw r2Error(400, "commit_mismatch", "Pack GitCommit SHA must match DeployRecord commitSha.");
  }
  return { commitSha: deploySha, deployRecord, gitCommit };
}

function buildDeployProvenancePackFromJson(body: any): { packBytes: Uint8Array; commitSha: string } {
  if (!body || typeof body !== "object" || Array.isArray(body)) {
    throw r2Error(400, "invalid_payload", "Expected a JSON object.");
  }
  if (typeof body.packBase64 === "string" && body.packBase64.trim()) {
    let packBytes: Uint8Array;
    try {
      packBytes = decodeBase64(body.packBase64.trim(), "packBase64");
    } catch (err: any) {
      throw r2Error(400, "invalid_pack", err?.message || "Invalid packBase64.");
    }
    if (packBytes.byteLength === 0 || packBytes.byteLength > DEPLOY_PROVENANCE_MAX_BYTES) {
      throw r2Error(400, "invalid_pack", "Deploy provenance pack size is out of bounds.");
    }
    const { commitSha } = inspectDeployProvenancePack(packBytes);
    return { packBytes, commitSha };
  }

  const rawCommit =
    typeof body.commitSha === "string"
      ? body.commitSha
      : typeof body.commit === "string"
        ? body.commit
        : typeof body.commit?.sha === "string"
          ? body.commit.sha
          : "";
  const commitSha = rawCommit.trim();
  if (!SHA40_RE.test(commitSha)) {
    throw r2Error(400, "invalid_commit", "commitSha must be a 40-character lowercase hex SHA.");
  }

  const worker = typeof body.worker === "string" && body.worker.trim() ? body.worker.trim() : "id-launchpad";
  const repoFullName =
    typeof body.repo === "string" && body.repo.trim()
      ? body.repo.trim()
      : typeof body.repo?.fullName === "string" && body.repo.fullName.trim()
        ? body.repo.fullName.trim()
        : "developing-today/code";
  const dtRepoUrl =
    typeof body.dtRepoUrl === "string" && body.dtRepoUrl.trim()
      ? body.dtRepoUrl.trim()
      : typeof body.dtRepo === "string" && body.dtRepo.trim()
        ? body.dtRepo.trim()
        : typeof body.dtRepo?.url === "string" && body.dtRepo.url.trim()
          ? body.dtRepo.url.trim()
          : undefined;
  const deployedAt =
    typeof body.deployedAt === "string" && body.deployedAt.trim() ? body.deployedAt.trim() : new Date().toISOString();
  const spdxExpression =
    typeof body.spdxExpression === "string" && body.spdxExpression.trim()
      ? body.spdxExpression.trim()
      : "MIT OR Apache-2.0";

  try {
    const b = createProvenanceBuilder();
    const repoRes = b.addRepo({
      fullName: repoFullName,
      ...(dtRepoUrl ? { dtRepoUrl } : {}),
    });
    const { commitId } = b.addGitCommit({
      sha: commitSha,
      repo: {
        fullName: repoFullName,
        ...(dtRepoUrl ? { dtRepoUrl } : {}),
      },
    });
    const deployId = b.addDeployRecord({
      worker,
      commitSha,
      deployedAt,
      commitId,
    });
    for (const tok of parseSpdxTokens(spdxExpression)) {
      const spdxId = b.addSpdxLicense(tok);
      b.addLink(deployId, PROVENANCE_RELATIONS.SPDX_LICENSE, spdxId, "");
      b.addLink(repoRes.repoId, PROVENANCE_RELATIONS.SPDX_LICENSE, spdxId, "");
    }
    if (Array.isArray(body.licenseFiles)) {
      for (const lf of body.licenseFiles) {
        if (!lf || typeof lf !== "object") throw new TypeError("Invalid licenseFiles entry");
        const filename =
          typeof lf.filename === "string" ? lf.filename.trim() : typeof lf.path === "string" ? lf.path.trim() : "";
        let bytes: Uint8Array;
        if (typeof lf.base64 === "string") {
          bytes = decodeBase64(lf.base64, "licenseFiles[].base64");
        } else if (typeof lf.text === "string") {
          bytes = r2Utf8.encode(lf.text);
        } else {
          throw new TypeError("licenseFiles entry must include text or base64");
        }
        const spdxIds = Array.isArray(lf.spdxIds) ? lf.spdxIds : lf.spdxId ? [lf.spdxId] : [];
        const res = b.addLicenseFile({ bytes, filename, spdxIds });
        b.addLink(deployId, PROVENANCE_RELATIONS.LICENSE_FILE, res.id, filename);
        b.addLink(repoRes.repoId, PROVENANCE_RELATIONS.LICENSE_FILE, res.id, filename);
      }
    }
    const { packBytes } = b.build();
    return { packBytes, commitSha };
  } catch (err: any) {
    throw r2Error(400, "invalid_payload", err?.message || "Invalid deploy provenance payload.");
  }
}

async function queryDeployProvenanceFromD1(db: D1Database, commitSha: string): Promise<Record<string, unknown> | null> {
  let commitId: string | null = null;
  let deployId: string | null = null;
  try {
    const propRows =
      (
        await db
          .prepare(
            `SELECT subject FROM objects
             WHERE subject IS NOT NULL
               AND json_extract(body, '$.kind') = 'property'
               AND json_extract(body, '$.key') = 'sha'
               AND json_extract(body, '$.value') = ?
             ORDER BY seq DESC
             LIMIT 10`,
          )
          .bind(commitSha)
          .all()
      ).results ?? [];

    for (const row of propRows as Array<{ subject?: string }>) {
      if (!row?.subject) continue;
      const linkRow = (await db
        .prepare(
          `SELECT src FROM objects
           WHERE dst = ?
             AND json_extract(body, '$.kind') = 'link'
             AND json_extract(body, '$.relation') = ?
           ORDER BY seq DESC
           LIMIT 1`,
        )
        .bind(row.subject, PROVENANCE_RELATIONS.DEPLOYED_COMMIT)
        .first()) as { src?: string } | null;
      if (linkRow?.src) {
        commitId = row.subject;
        deployId = linkRow.src;
        break;
      }
    }

    if (!deployId) {
      const deployRows =
        (
          await db
            .prepare(
              `SELECT o.id, b.data FROM objects o
               JOIN blobs b ON b.hash = o.hash
               WHERE json_extract(o.body, '$.label') = ?
               ORDER BY o.seq DESC
               LIMIT 50`,
            )
            .bind(PROVENANCE_SCHEMAS.DEPLOY_RECORD)
            .all()
        ).results ?? [];
      for (const row of deployRows as Array<{ id?: string; data?: unknown }>) {
        const parsed = decodeD1BlobJson(row.data);
        if (parsed?.commitSha === commitSha && row.id) {
          deployId = row.id;
          const commitLink = (await db
            .prepare(
              `SELECT dst FROM objects
               WHERE src = ?
                 AND json_extract(body, '$.kind') = 'link'
                 AND json_extract(body, '$.relation') = ?
               ORDER BY seq DESC
               LIMIT 1`,
            )
            .bind(deployId, PROVENANCE_RELATIONS.DEPLOYED_COMMIT)
            .first()) as { dst?: string } | null;
          commitId = commitLink?.dst ?? null;
          break;
        }
      }
    }
  } catch (err: any) {
    const msg = String(err?.message || err || "");
    if (msg.includes("no such table")) return null;
    throw err;
  }

  if (!deployId || !commitId) return null;

  const loadObjectRow = async (oid: string | null) => {
    if (!oid) return null;
    return (await db
      .prepare(
        `SELECT o.id, o.body, o.hash, b.size AS blob_size, b.data AS blob_data
         FROM objects o
         LEFT JOIN blobs b ON b.hash = o.hash
         WHERE o.id = ?
         LIMIT 1`,
      )
      .bind(oid)
      .first()) as {
      id: string;
      body: string;
      hash: string | null;
      blob_size: number | null;
      blob_data: unknown;
    } | null;
  };

  const deployRow = await loadObjectRow(deployId);
  const commitRow = await loadObjectRow(commitId);
  const deployRecord = decodeD1BlobJson(deployRow?.blob_data);
  const gitCommit = decodeD1BlobJson(commitRow?.blob_data);
  if (!deployRecord || !gitCommit) return null;

  const commitLinks =
    (
      await db
        .prepare(
          `SELECT body, dst FROM objects
           WHERE src = ? AND json_extract(body, '$.kind') = 'link'
           ORDER BY seq ASC`,
        )
        .bind(commitId)
        .all()
    ).results ?? [];

  let repoId: string | null = null;
  let githubRepoId: string | null = null;
  let dtRepoId: string | null = null;
  for (const row of commitLinks as Array<{ body: string; dst: string }>) {
    let link: any;
    try {
      link = JSON.parse(row.body);
    } catch {
      continue;
    }
    if (link.relation === PROVENANCE_RELATIONS.COMMIT_OF) repoId = row.dst;
    else if (link.relation === PROVENANCE_RELATIONS.IN_REPO) githubRepoId = row.dst;
    else if (link.relation === PROVENANCE_RELATIONS.IN_DT_REPO) dtRepoId = row.dst;
  }

  const [repoRow, githubRepoRow, dtRepoRow] = await Promise.all([
    loadObjectRow(repoId),
    loadObjectRow(githubRepoId),
    loadObjectRow(dtRepoId),
  ]);
  const repo = decodeD1BlobJson(repoRow?.blob_data);
  const githubRepo = decodeD1BlobJson(githubRepoRow?.blob_data);
  const dtRepo = decodeD1BlobJson(dtRepoRow?.blob_data);

  const spdxObjectIds = new Set<string>();
  const licenseLinkEntries: Array<{ filename: string; id: string }> = [];
  const seenLicenseLinks = new Set<string>();

  const collectLinksFrom = async (srcId: string | null) => {
    if (!srcId) return;
    const links =
      (
        await db
          .prepare(
            `SELECT body, dst FROM objects
             WHERE src = ? AND json_extract(body, '$.kind') = 'link'
             ORDER BY seq ASC`,
          )
          .bind(srcId)
          .all()
      ).results ?? [];
    for (const row of links as Array<{ body: string; dst: string }>) {
      let link: any;
      try {
        link = JSON.parse(row.body);
      } catch {
        continue;
      }
      if (link.relation === PROVENANCE_RELATIONS.SPDX_LICENSE && row.dst) {
        spdxObjectIds.add(row.dst);
      } else if (link.relation === PROVENANCE_RELATIONS.LICENSE_FILE && row.dst) {
        const filename = typeof link.note === "string" ? link.note : "";
        const dedupeKey = `${filename}\0${row.dst}`;
        if (!seenLicenseLinks.has(dedupeKey)) {
          seenLicenseLinks.add(dedupeKey);
          licenseLinkEntries.push({ filename, id: row.dst });
        }
      }
    }
  };

  await collectLinksFrom(deployId);
  if (licenseLinkEntries.length === 0 && spdxObjectIds.size === 0 && repoId) {
    await collectLinksFrom(repoId);
  }
  if (licenseLinkEntries.length === 0 && spdxObjectIds.size === 0) {
    try {
      const packMembers =
        (
          await db
            .prepare(
              `SELECT o.id, o.body FROM members m
               JOIN objects o ON o.id = m.member
               WHERE m.root = (SELECT root FROM members WHERE member = ? LIMIT 1)`,
            )
            .bind(deployId)
            .all()
        ).results ?? [];
      for (const row of packMembers as Array<{ id: string; body: string }>) {
        let obj: any;
        try {
          obj = JSON.parse(row.body);
        } catch {
          continue;
        }
        if (obj?.kind === "file" && obj.label === PROVENANCE_SCHEMAS.SPDX_LICENSE) {
          spdxObjectIds.add(row.id);
        } else if (obj?.kind === "file" && obj.label === PROVENANCE_SCHEMAS.LICENSE_FILE) {
          const dedupeKey = `\0${row.id}`;
          if (!seenLicenseLinks.has(dedupeKey)) {
            seenLicenseLinks.add(dedupeKey);
            licenseLinkEntries.push({ filename: "", id: row.id });
          }
        }
      }
    } catch {}
  }

  const spdxMap: Record<string, string> = {};
  const spdxTokenByOid = new Map<string, string>();
  const resolveSpdxOid = async (oid: string): Promise<string | null> => {
    if (spdxTokenByOid.has(oid)) return spdxTokenByOid.get(oid)!;
    const row = await loadObjectRow(oid);
    const rec = decodeD1BlobJson(row?.blob_data);
    if (typeof rec?.spdxId === "string" && rec.spdxId) {
      spdxTokenByOid.set(oid, rec.spdxId);
      spdxMap[rec.spdxId] = oid;
      return rec.spdxId;
    }
    return null;
  };

  for (const oid of spdxObjectIds) {
    await resolveSpdxOid(oid);
  }

  const licenseFiles: Array<{ filename: string; id: string; hash: string; size: number; spdxIds: string[] }> = [];
  for (const entry of licenseLinkEntries) {
    const lfRow = await loadObjectRow(entry.id);
    if (!lfRow || !lfRow.hash) continue;
    let descriptorSize = typeof lfRow.blob_size === "number" ? lfRow.blob_size : 0;
    try {
      const desc = JSON.parse(lfRow.body);
      if (typeof desc?.size === "number") descriptorSize = desc.size;
    } catch {}
    const lfSpdxLinks =
      (
        await db
          .prepare(
            `SELECT dst FROM objects
             WHERE src = ?
               AND json_extract(body, '$.kind') = 'link'
               AND json_extract(body, '$.relation') = ?
             ORDER BY seq ASC`,
          )
          .bind(entry.id, PROVENANCE_RELATIONS.SPDX_LICENSE)
          .all()
      ).results ?? [];
    const lfSpdxTokens: string[] = [];
    for (const sRow of lfSpdxLinks as Array<{ dst?: string }>) {
      if (!sRow?.dst) continue;
      const tok = await resolveSpdxOid(sRow.dst);
      if (tok && !lfSpdxTokens.includes(tok)) lfSpdxTokens.push(tok);
    }
    lfSpdxTokens.sort(codepointOrder);
    licenseFiles.push({
      filename: entry.filename,
      id: lfRow.id,
      hash: lfRow.hash,
      size: descriptorSize,
      spdxIds: lfSpdxTokens,
    });
  }

  licenseFiles.sort((a, b) => codepointOrder(a.filename, b.filename) || codepointOrder(a.id, b.id));
  const sortedSpdxMap: Record<string, string> = {};
  const sortedSpdxTokens = Object.keys(spdxMap).sort(codepointOrder);
  for (const tok of sortedSpdxTokens) sortedSpdxMap[tok] = spdxMap[tok];

  const licenseFileIds = licenseFiles.map(({ filename, id, hash, spdxIds }) => ({
    filename,
    id,
    hash,
    spdxIds,
  }));

  return {
    ok: true,
    persisted: true,
    commitSha,
    ids: {
      repoId,
      githubRepoId,
      dtRepoId,
      commitId,
      deployId,
      spdxIds: sortedSpdxMap,
      licenseFileIds,
    },
    deployRecord,
    gitCommit,
    repo,
    githubRepo,
    dtRepo,
    spdxIds: sortedSpdxTokens,
    licenseFiles,
  };
}

async function handleDeployProvenance(request: Request, env: Env, url: URL): Promise<Response> {
  const method = request.method.toUpperCase();
  const privateHeaders = {
    "cache-control": "private, no-store",
    "x-content-type-options": "nosniff",
  };
  const publicHeaders = {
    "cache-control": "public, max-age=60, stale-while-revalidate=300",
    "x-content-type-options": "nosniff",
    "access-control-allow-origin": "*",
  };

  if (method === "GET" || method === "HEAD") {
    if (!env.GRAPH || !env.GRAPH_BLOBS) {
      return Response.json(
        { ok: false, error: "provenance_unavailable", message: "Provenance graph storage is unavailable." },
        { status: 503, headers: privateHeaders },
      );
    }

    const seen = new Set<string>();
    for (const key of url.searchParams.keys()) {
      if (key !== "commit") {
        return Response.json(
          { ok: false, error: "invalid_query", message: `Unknown query parameter "${key}".` },
          { status: 400, headers: privateHeaders },
        );
      }
      if (seen.has(key)) {
        return Response.json(
          { ok: false, error: "invalid_query", message: `Duplicate query parameter "${key}".` },
          { status: 400, headers: privateHeaders },
        );
      }
      seen.add(key);
    }

    const rawCommitParam = url.searchParams.get("commit");
    const envVersion = typeof env.VERSION === "string" ? env.VERSION.trim().toLowerCase() : "";
    let commitSha: string;
    if (rawCommitParam !== null) {
      if (!SHA40_RE.test(rawCommitParam)) {
        return Response.json(
          { ok: false, error: "invalid_commit", message: "commit must be a 40-character lowercase hex SHA." },
          { status: 400, headers: privateHeaders },
        );
      }
      commitSha = rawCommitParam;
    } else if (SHA40_RE.test(envVersion)) {
      commitSha = envVersion;
    } else {
      return Response.json(
        { ok: false, persisted: false, error: "not_found", message: "No valid deploy commit version configured." },
        { status: 404, headers: privateHeaders },
      );
    }

    let record = await queryDeployProvenanceFromD1(env.GRAPH, commitSha);
    if (!record && commitSha === envVersion && env.STARTER) {
      try {
        const assetRes = await env.STARTER.fetch(
          new Request(new URL(DEPLOY_PROVENANCE_PACK_ASSET, url).href, { method: "GET" }),
        );
        if (assetRes.ok) {
          const packBytes = new Uint8Array(await assetRes.arrayBuffer());
          if (packBytes.byteLength > 0 && packBytes.byteLength <= DEPLOY_PROVENANCE_MAX_BYTES) {
            const inspected = inspectDeployProvenancePack(packBytes);
            if (inspected.commitSha === commitSha) {
              await ingestProvenanceGraph(env.GRAPH, env.GRAPH_BLOBS, packBytes, {
                actor: "id:deploy",
                room: "deploy-provenance",
                createPackRoot: true,
              });
              record = await queryDeployProvenanceFromD1(env.GRAPH, commitSha);
            }
          }
        }
      } catch {
        // Leave record null so caller receives honest 404/error if self-ingest could not complete.
      }
    }

    if (!record) {
      return Response.json(
        { ok: false, persisted: false, error: "not_found", commitSha },
        { status: 404, headers: privateHeaders },
      );
    }
    if (method === "HEAD") {
      return new Response(null, {
        status: 200,
        headers: { ...publicHeaders, "content-type": "application/json; charset=utf-8" },
      });
    }
    return Response.json(record, { status: 200, headers: publicHeaders });
  }

  if (method === "POST") {
    if (!isConfiguredSecret(env.DEPLOY_PROVENANCE_TOKEN)) {
      return Response.json(
        { ok: false, error: "deploy_provenance_unconfigured", message: "DEPLOY_PROVENANCE_TOKEN is not configured." },
        { status: 503, headers: privateHeaders },
      );
    }
    const authHeader = request.headers.get("authorization") || "";
    const bearerMatch = /^Bearer (.+)$/.exec(authHeader);
    if (!bearerMatch || !deployProvenanceTokenEqual(bearerMatch[1], env.DEPLOY_PROVENANCE_TOKEN)) {
      return Response.json(
        { ok: false, error: "unauthorized", message: "Invalid or missing bearer token." },
        { status: 401, headers: privateHeaders },
      );
    }
    if (!env.GRAPH || !env.GRAPH_BLOBS) {
      return Response.json(
        { ok: false, error: "provenance_unavailable", message: "Provenance graph storage is unavailable." },
        { status: 503, headers: privateHeaders },
      );
    }

    const mediaType = (request.headers.get("content-type") || "").split(";")[0].trim().toLowerCase();
    try {
      let packBytes: Uint8Array;
      let commitSha: string;
      if (mediaType === "application/octet-stream" || mediaType === "application/vnd.id.graph-pack+v2") {
        const raw = new Uint8Array(await request.arrayBuffer());
        if (raw.byteLength === 0) throw r2Error(400, "empty_body", "Deploy provenance pack body is empty.");
        if (raw.byteLength > DEPLOY_PROVENANCE_MAX_BYTES) {
          throw r2Error(413, "payload_too_large", "Deploy provenance pack exceeds 4 MiB.");
        }
        packBytes = raw;
        commitSha = inspectDeployProvenancePack(packBytes).commitSha;
      } else if (mediaType === "application/json") {
        const raw = new Uint8Array(await request.arrayBuffer());
        if (raw.byteLength === 0) throw r2Error(400, "empty_body", "JSON payload is empty.");
        if (raw.byteLength > DEPLOY_PROVENANCE_MAX_BYTES) {
          throw r2Error(413, "payload_too_large", "JSON payload exceeds 4 MiB.");
        }
        let body: any;
        try {
          body = JSON.parse(deployProvUtf8Dec.decode(raw));
        } catch {
          throw r2Error(400, "invalid_json", "Request body is not valid JSON.");
        }
        const built = buildDeployProvenancePackFromJson(body);
        packBytes = built.packBytes;
        commitSha = built.commitSha;
      } else {
        return Response.json(
          {
            ok: false,
            error: "unsupported_media_type",
            message: "Use application/octet-stream, application/vnd.id.graph-pack+v2, or application/json.",
          },
          { status: 415, headers: privateHeaders },
        );
      }

      await ingestProvenanceGraph(env.GRAPH, env.GRAPH_BLOBS, packBytes, {
        actor: "id:deploy",
        room: "deploy-provenance",
        createPackRoot: true,
      });
      const verified = await queryDeployProvenanceFromD1(env.GRAPH, commitSha);
      if (!verified) {
        return Response.json(
          { ok: false, persisted: false, error: "persistence_verification_failed", commitSha },
          { status: 500, headers: privateHeaders },
        );
      }
      return Response.json(verified, { status: 200, headers: privateHeaders });
    } catch (err: any) {
      const status = typeof err?.status === "number" ? err.status : 400;
      return Response.json(
        {
          ok: false,
          error: err?.code || "invalid_request",
          message: err?.message || "Invalid deploy provenance request.",
        },
        { status, headers: privateHeaders },
      );
    }
  }

  return Response.json(
    { ok: false, error: "method_not_allowed", message: "Use GET, HEAD, or POST." },
    { status: 405, headers: { ...privateHeaders, allow: "GET, HEAD, POST" } },
  );
}

interface ParsedRocOpsPayload {
  schema: string;
  operations: unknown[];
  operationCount: number;
  appCount: number;
  commitFromBody: string | null;
  canonicalBytes: Uint8Array;
  blobHash: string;
}

async function parseRocOpsPayload(raw: Uint8Array): Promise<ParsedRocOpsPayload> {
  if (raw.byteLength === 0) {
    throw r2Error(400, "empty_body", "Roc provenance operations payload is empty.");
  }
  if (raw.byteLength > ROC_OPS_PROVENANCE_MAX_BYTES) {
    throw r2Error(413, "payload_too_large", "Roc provenance operations payload exceeds 8 MiB.");
  }
  let body: any;
  try {
    body = JSON.parse(deployProvUtf8Dec.decode(raw));
  } catch {
    throw r2Error(400, "invalid_json", "Request body is not valid JSON.");
  }
  if (!body || typeof body !== "object" || Array.isArray(body)) {
    throw r2Error(400, "invalid_payload", "Roc provenance payload must be a JSON object.");
  }
  if (body.schema !== ROC_OPS_PROVENANCE_SCHEMA) {
    throw r2Error(400, "invalid_schema", `Roc provenance payload schema must be "${ROC_OPS_PROVENANCE_SCHEMA}".`);
  }
  if (!Array.isArray(body.operations) || body.operations.length === 0) {
    throw r2Error(400, "invalid_operations", "Roc provenance payload must include a non-empty operations array.");
  }
  let commitFromBody: string | null = null;
  if (body.commit !== undefined && body.commit !== null) {
    const rawCommit = typeof body.commit === "string" ? body.commit.trim().toLowerCase() : "";
    if (!SHA40_RE.test(rawCommit)) {
      throw r2Error(400, "invalid_commit", "body.commit must be a 40-character lowercase hex SHA.");
    }
    commitFromBody = rawCommit;
  }
  const appNames = new Set<string>();
  for (let i = 0; i < body.operations.length; i++) {
    const item = body.operations[i];
    if (typeof item !== "object" || item === null || Array.isArray(item)) {
      throw r2Error(400, "invalid_operations", `Roc provenance operation at index ${i} must be a plain JSON object.`);
    }
    const opName = (item as Record<string, unknown>).op;
    if (typeof opName !== "string" || !ROC_OPS_VALID_OPS.has(opName)) {
      throw r2Error(
        400,
        "invalid_operations",
        `Roc provenance operation at index ${i} has invalid op; expected one of: node, ref, link, property, file.`,
      );
    }
    if (
      opName === "node" &&
      (item as Record<string, unknown>).namespace === "roc-app" &&
      typeof (item as Record<string, unknown>).name === "string" &&
      ((item as Record<string, unknown>).name as string).trim()
    ) {
      appNames.add(((item as Record<string, unknown>).name as string).trim());
    }
  }
  const canonicalBytes = canonicalJsonBytes({
    schema: ROC_OPS_PROVENANCE_SCHEMA,
    operations: body.operations,
  });
  const shaBuf = await crypto.subtle.digest("SHA-256", canonicalBytes);
  const blobHash = [...new Uint8Array(shaBuf)].map((b) => b.toString(16).padStart(2, "0")).join("");
  return {
    schema: ROC_OPS_PROVENANCE_SCHEMA,
    operations: body.operations,
    operationCount: body.operations.length,
    appCount: appNames.size,
    commitFromBody,
    canonicalBytes,
    blobHash,
  };
}

async function ingestRocOpsProvenance(
  db: D1Database,
  bucket: R2Bucket,
  commitSha: string,
  parsed: ParsedRocOpsPayload,
): Promise<void> {
  await bucket.put(`roc-provenance/${parsed.blobHash}.json`, parsed.canonicalBytes, {
    httpMetadata: { contentType: "application/json; charset=utf-8" },
  });
  const b = createProvenanceBuilder();
  const opsNodeId = b.addFile(parsed.canonicalBytes, {
    format: "json",
    label: ROC_OPS_PROVENANCE_SCHEMA,
    schema: ROC_OPS_PROVENANCE_SCHEMA,
  });
  const recordId = b.addRecord(ROC_OPS_RECORD_SCHEMA, {
    commit: commitSha,
    opsSchema: parsed.schema,
    operationCount: parsed.operationCount,
    appCount: parsed.appCount,
    blobHash: parsed.blobHash,
    opsNodeId,
  });
  b.addProperty(recordId, "roc_ops_commit", commitSha);
  b.addProperty(recordId, "roc_ops_blob_sha256", parsed.blobHash);
  b.addLink(recordId, "roc-ops-blob", opsNodeId, "");
  const { packBytes } = b.build();
  await ingestProvenanceGraph(db, bucket, packBytes, {
    actor: "id:deploy",
    room: "roc-provenance",
    createPackRoot: true,
  });
}

async function queryRocOpsProvenanceFromD1(db: D1Database, commitSha: string): Promise<Record<string, unknown> | null> {
  let recordId: string | null = null;
  try {
    const propRow = (await db
      .prepare(
        `SELECT subject FROM objects
         WHERE subject IS NOT NULL
           AND json_extract(body, '$.kind') = 'property'
           AND json_extract(body, '$.key') = 'roc_ops_commit'
           AND json_extract(body, '$.value') = ?
         ORDER BY seq DESC
         LIMIT 1`,
      )
      .bind(commitSha)
      .first()) as { subject?: string } | null;
    if (propRow?.subject) {
      recordId = propRow.subject;
    }
  } catch (err: any) {
    const msg = String(err?.message || err || "");
    if (msg.includes("no such table")) return null;
    throw err;
  }
  if (!recordId) return null;

  const row = (await db
    .prepare(
      `SELECT o.id, b.data AS blob_data
       FROM objects o
       LEFT JOIN blobs b ON b.hash = o.hash
       WHERE o.id = ?
       LIMIT 1`,
    )
    .bind(recordId)
    .first()) as { id: string; blob_data: unknown } | null;
  const record = decodeD1BlobJson(row?.blob_data);
  if (!record || record.commit !== commitSha) return null;

  return {
    ok: true,
    ingested: true,
    persisted: true,
    source: "d1",
    commit: record.commit,
    schema: record.opsSchema ?? ROC_OPS_PROVENANCE_SCHEMA,
    operationCount: Number(record.operationCount) || 0,
    appCount: Number(record.appCount) || 0,
    blobHash: String(record.blobHash || ""),
    recordId: row!.id,
  };
}

async function handlePackagedProvenance(request: Request, env: Env, url: URL): Promise<Response> {
  const method = request.method.toUpperCase();
  const privateHeaders = {
    "cache-control": "private, no-store",
    "x-content-type-options": "nosniff",
  };
  if (method !== "GET" && method !== "HEAD") {
    return Response.json(
      { ok: false, error: "method_not_allowed" },
      { status: 405, headers: { ...privateHeaders, allow: "GET, HEAD" } },
    );
  }
  const notFound = () =>
    new Response(method === "HEAD" ? null : JSON.stringify({ ok: false, error: "not_found" }), {
      status: 404,
      headers: { ...privateHeaders, "content-type": "application/json; charset=utf-8" },
    });
  if (!env.STARTER) return notFound();
  try {
    const assetRes = await env.STARTER.fetch(
      new Request(new URL(packagedProvenancePath, url).href, { method: "GET" }),
    );
    if (!assetRes.ok) {
      await assetRes.body?.cancel().catch(() => {});
      return notFound();
    }
    const headers: Record<string, string> = {
      "cache-control": "public, max-age=60, stale-while-revalidate=300",
      "x-content-type-options": "nosniff",
      "access-control-allow-origin": "*",
      "content-type": "application/json; charset=utf-8",
    };
    const etag = assetRes.headers.get("etag");
    if (etag) headers.etag = etag;
    if (method === "HEAD") {
      await assetRes.body?.cancel().catch(() => {});
      return new Response(null, { status: 200, headers });
    }
    return new Response(assetRes.body, { status: 200, headers });
  } catch {
    return notFound();
  }
}

async function handleRocOpsProvenance(request: Request, env: Env, url: URL): Promise<Response> {
  const method = request.method.toUpperCase();
  const privateHeaders = {
    "cache-control": "private, no-store",
    "x-content-type-options": "nosniff",
  };
  const publicHeaders = {
    "cache-control": "public, max-age=60, stale-while-revalidate=300",
    "x-content-type-options": "nosniff",
    "access-control-allow-origin": "*",
  };

  if (method === "GET" || method === "HEAD") {
    if (!env.GRAPH || !env.GRAPH_BLOBS) {
      return Response.json(
        { ok: false, error: "provenance_unavailable", message: "Provenance graph storage is unavailable." },
        { status: 503, headers: privateHeaders },
      );
    }

    const seen = new Set<string>();
    for (const key of url.searchParams.keys()) {
      if (key !== "commit") {
        return Response.json(
          { ok: false, error: "invalid_query", message: `Unknown query parameter "${key}".` },
          { status: 400, headers: privateHeaders },
        );
      }
      if (seen.has(key)) {
        return Response.json(
          { ok: false, error: "invalid_query", message: `Duplicate query parameter "${key}".` },
          { status: 400, headers: privateHeaders },
        );
      }
      seen.add(key);
    }

    const rawCommitParam = url.searchParams.get("commit");
    const envVersion = typeof env.VERSION === "string" ? env.VERSION.trim().toLowerCase() : "";
    let commitSha: string;
    if (rawCommitParam !== null) {
      if (!SHA40_RE.test(rawCommitParam)) {
        return Response.json(
          { ok: false, error: "invalid_commit", message: "commit must be a 40-character lowercase hex SHA." },
          { status: 400, headers: privateHeaders },
        );
      }
      commitSha = rawCommitParam;
    } else if (SHA40_RE.test(envVersion)) {
      commitSha = envVersion;
    } else {
      return Response.json(
        {
          ok: false,
          persisted: false,
          ingested: false,
          error: "not_found",
          message: "No valid deploy commit version configured.",
        },
        { status: 404, headers: privateHeaders },
      );
    }

    let record = await queryRocOpsProvenanceFromD1(env.GRAPH, commitSha);
    if (!record && commitSha === envVersion && env.STARTER) {
      try {
        const assetRes = await env.STARTER.fetch(
          new Request(new URL(ROC_OPS_PROVENANCE_ASSET, url).href, { method: "GET" }),
        );
        if (assetRes.ok) {
          const opsBytes = new Uint8Array(await assetRes.arrayBuffer());
          const parsed = await parseRocOpsPayload(opsBytes);
          await ingestRocOpsProvenance(env.GRAPH, env.GRAPH_BLOBS, commitSha, parsed);
          record = await queryRocOpsProvenanceFromD1(env.GRAPH, commitSha);
        }
      } catch {
        // Leave record null so caller receives honest 404 if self-ingest could not complete.
      }
    }

    if (!record) {
      return Response.json(
        { ok: false, persisted: false, ingested: false, error: "not_found", commit: commitSha },
        { status: 404, headers: privateHeaders },
      );
    }
    if (method === "HEAD") {
      return new Response(null, {
        status: 200,
        headers: { ...publicHeaders, "content-type": "application/json; charset=utf-8" },
      });
    }
    return Response.json(record, { status: 200, headers: publicHeaders });
  }

  if (method === "POST") {
    if (!isConfiguredSecret(env.DEPLOY_PROVENANCE_TOKEN)) {
      return Response.json(
        { ok: false, error: "deploy_provenance_unconfigured", message: "DEPLOY_PROVENANCE_TOKEN is not configured." },
        { status: 503, headers: privateHeaders },
      );
    }
    const authHeader = request.headers.get("authorization") || "";
    const bearerMatch = /^Bearer (.+)$/.exec(authHeader);
    if (!bearerMatch || !deployProvenanceTokenEqual(bearerMatch[1], env.DEPLOY_PROVENANCE_TOKEN)) {
      return Response.json(
        { ok: false, error: "unauthorized", message: "Invalid or missing bearer token." },
        { status: 401, headers: privateHeaders },
      );
    }
    if (!env.GRAPH || !env.GRAPH_BLOBS) {
      return Response.json(
        { ok: false, error: "provenance_unavailable", message: "Provenance graph storage is unavailable." },
        { status: 503, headers: privateHeaders },
      );
    }

    try {
      const seen = new Set<string>();
      for (const key of url.searchParams.keys()) {
        if (key !== "commit") {
          throw r2Error(400, "invalid_query", `Unknown query parameter "${key}".`);
        }
        if (seen.has(key)) {
          throw r2Error(400, "invalid_query", `Duplicate query parameter "${key}".`);
        }
        seen.add(key);
      }

      const raw = new Uint8Array(await request.arrayBuffer());
      const parsed = await parseRocOpsPayload(raw);
      const rawCommitQuery = url.searchParams.get("commit");
      const envVersion = typeof env.VERSION === "string" ? env.VERSION.trim().toLowerCase() : "";
      let commitSha: string;
      if (rawCommitQuery !== null) {
        if (!SHA40_RE.test(rawCommitQuery)) {
          throw r2Error(400, "invalid_commit", "commit must be a 40-character lowercase hex SHA.");
        }
        if (parsed.commitFromBody && parsed.commitFromBody !== rawCommitQuery) {
          throw r2Error(400, "commit_mismatch", "Query parameter commit does not match body.commit.");
        }
        commitSha = rawCommitQuery;
      } else if (parsed.commitFromBody) {
        commitSha = parsed.commitFromBody;
      } else if (SHA40_RE.test(envVersion)) {
        commitSha = envVersion;
      } else {
        throw r2Error(400, "missing_commit", "Provide commit via ?commit=<sha>, body.commit, or env.VERSION.");
      }

      await ingestRocOpsProvenance(env.GRAPH, env.GRAPH_BLOBS, commitSha, parsed);
      const verified = await queryRocOpsProvenanceFromD1(env.GRAPH, commitSha);
      if (!verified) {
        return Response.json(
          { ok: false, ingested: false, persisted: false, error: "persistence_verification_failed", commit: commitSha },
          { status: 500, headers: privateHeaders },
        );
      }
      return Response.json(verified, { status: 200, headers: privateHeaders });
    } catch (err: any) {
      const status = typeof err?.status === "number" ? err.status : 400;
      return Response.json(
        {
          ok: false,
          error: err?.code || "invalid_request",
          message: err?.message || "Invalid Roc provenance operations request.",
        },
        { status, headers: privateHeaders },
      );
    }
  }

  return Response.json(
    { ok: false, error: "method_not_allowed", message: "Use GET, HEAD, or POST." },
    { status: 405, headers: { ...privateHeaders, allow: "GET, HEAD, POST" } },
  );
}

export class PublicLaunchpad {
  accounts: PublisherAccounts;
  private receiveMailReceipt: (request: Request) => Promise<Response>;
  private maintainPrimaries: (request: Request) => Promise<Response>;
  private roomSeats = new Map<string, { game: string; version: string; code: string; expires: number }>();
  liveModule?: WebAssembly.Module;
  realmModule?: WebAssembly.Module;
  gardenModule?: WebAssembly.Module;
  vmCoreModules?: Record<string, WebAssembly.Module>;
  constructor(
    private state: DurableObjectState,
    private env: Env,
  ) {
    this.accounts = new PublisherAccounts(
      state.storage,
      env.GOOGLE_CLIENT_ID,
      env.GOOGLE_ANDROID_CLIENT_ID,
      (actorId: string, sessionHashes: string[]) =>
        revokePrivateSessions(this.env.STORE, actorId, sessionHashes, (p: Promise<unknown>) => this.state.waitUntil(p)),
    );
    this.receiveMailReceipt = catalogMail(state, env, this.accounts);
    this.maintainPrimaries = primaryMaintenance(state, env, this.accounts);
  }
  // Bound write attempts before hashing, storage or remote I/O. An expired
  // window is reusable even after hibernation. Quotas remain provisional.
  admitGraph(actor: string, max = 30, bytes?: number, maxBytes?: number) {
    if (!Number.isSafeInteger(max) || max < 1) return false;
    const sql = this.state.storage.sql;
    const minute = Math.floor(Date.now() / 60000);
    if (bytes !== undefined || maxBytes !== undefined) {
      if (
        !Number.isSafeInteger(bytes) ||
        (bytes as number) < 0 ||
        !Number.isSafeInteger(maxBytes) ||
        (maxBytes as number) < 0 ||
        (bytes as number) > (maxBytes as number)
      ) {
        return false;
      }
      sql.exec(
        "CREATE TABLE IF NOT EXISTS graph_byte_limits(actor TEXT PRIMARY KEY, window_start INTEGER, n INTEGER, bytes INTEGER)",
      );
      sql.exec("CREATE INDEX IF NOT EXISTS graph_byte_limits_window ON graph_byte_limits(window_start)");
      sql.exec("DELETE FROM graph_byte_limits WHERE window_start < ?", minute);
      return (
        sql
          .exec(
            `INSERT INTO graph_byte_limits VALUES(?,?,1,?)
      ON CONFLICT(actor) DO UPDATE SET n=n+1, bytes=bytes+excluded.bytes WHERE n<? AND bytes+excluded.bytes<=? RETURNING n`,
            actor,
            minute,
            bytes,
            max,
            maxBytes,
          )
          .toArray().length === 1
      );
    }
    sql.exec("CREATE TABLE IF NOT EXISTS graph_limits(actor TEXT PRIMARY KEY, window_start INTEGER, n INTEGER)");
    sql.exec("CREATE INDEX IF NOT EXISTS graph_limits_window ON graph_limits(window_start)");
    sql.exec("DELETE FROM graph_limits WHERE window_start < ?", minute);
    return (
      sql
        .exec(
          `INSERT INTO graph_limits VALUES(?,?,1)
      ON CONFLICT(actor) DO UPDATE SET n=n+1 WHERE n<? RETURNING n`,
          actor,
          minute,
          max,
        )
        .toArray().length === 1
    );
  }
  async alarm() {
    if (await sweepSaves(this.state, this.env.GRAPH_BLOBS)) return;
    if (await sweepRuns(this.state, this.env.GRAPH_BLOBS)) return;
    await sweepPackages(this.state.storage, this.env.PACKAGES);
  }
  // Only chat accepts hibernating sockets. Existing game actors use
  // ordinary WebSocket listeners with their own input protocols.
  webSocketMessage(socket: WebSocket) {
    closeReader(socket, 1008);
  }
  webSocketError(socket: WebSocket) {
    closeReader(socket, 1011);
  }
  webSocketClose(socket: WebSocket) {
    closeReader(socket);
  }
  async fetch(request: Request) {
    const started = performance.now();
    const response = await this.respond(request);
    // The catalog token is a round trip. This one measures only the
    // request inside the actor. Never reconstruct a WebSocket upgrade.
    if (response.status === 101) return response;
    const elapsed = Math.max(0, performance.now() - started);
    return withTimingEntries(response, [`id-do;dur=${elapsed.toFixed(2)}`]);
  }

  private async respond(request: Request) {
    const { pathname: path, origin } = new URL(request.url);
    if (path === notificationPath)
      return catalogNotifications(request, this.env, this.state, this.accounts, (actor: string) =>
        this.admitGraph("mail-notifications:" + actor, 60),
      );
    if (path === mailReceiptPath) return this.receiveMailReceipt(request);
    if (path === primaryMaintenancePath) return this.maintainPrimaries(request);
    if (path === internalPrimary) return operatorClaim(request, this.env, this.accounts.namespaces);
    if (path.startsWith(weightsPath)) return readPublishedWeights(request, this.accounts.namespaces);
    if (path === roomPath)
      return roomResponse(
        request,
        this.roomSeats,
        request.method === "POST" ? await this.accounts.actor(request) : null,
        (id: string, max: number) => this.admitGraph("room:" + id, max),
        this.env.ROOM_DIRECTORY_ORIGINS,
      );
    if (path === keysPath || path === playerKeysPath || path.startsWith(evidencePath))
      return evidenceResponse(
        request,
        runEnvironment(this.env, origin),
        request.method === "PUT" ? await this.accounts.actor(request) : null,
        (id: string) => this.admitGraph("evidence:" + id, 6),
      );
    if (path === chatInternal) return serveChat(this.state, this.env.STORE, request);
    if (path === livePath) return serveLive(this, request, this.liveModule, this.state, this.env.STORE);
    if (path === pairRelayInternal) return servePairRelay(this, request, this.state, this.env.STORE);
    if (path === privateStreamInternal) return servePrivateStream(this.state, request, this.env.STORE);
    if (path === privateStreamNotifyInternal) return deliverPrivateNotice(this.state, request, this.env.STORE);
    if (path === privateStreamRevokeInternal) return revokePrivateStream(this.state, request, this.env.STORE);
    if (path === reachPath) return serveReach(this, this.state, request);
    if (path.startsWith("/internal/drift-haven/")) return serveHaven(this.state, this.env.STORE, request);
    if (path === "/internal/warehouse/state" && request.method === "GET") {
      const catalog = storeCatalog(this.state.storage);
      const placements = this.state.storage.transactionSync(() => catalog.listPlacements().placements);
      const arcadeLayout = catalog.getArcadeLayout().slots;
      return Response.json({ ok: true, placements, arcadeLayout });
    }
    if (path === "/internal/warehouse/writeback" && request.method === "POST") {
      let body: any;
      try {
        body = await request.json();
      } catch {
        return Response.json({ error: "Invalid JSON" }, { status: 400 });
      }
      const catalog = storeCatalog(this.state.storage);
      if (body?.kind === "arcade-layout") {
        try {
          const res = this.state.storage.transactionSync(() =>
            catalog.applyExternalArcadeLayout(body.slots ?? null, String(body.actor || "super-world")),
          );
          return Response.json(res);
        } catch (err: any) {
          return Response.json({ error: err?.message || "Invalid arcade layout" }, { status: err?.status || 400 });
        }
      }
      if (body?.kind === "placements") {
        const res = this.state.storage.transactionSync(() =>
          catalog.applyExternalPlacements(body.placements ?? [], {
            history: body.history ?? [],
            replace: body.replace === true,
          }),
        );
        return Response.json(res);
      }
      return Response.json({ error: "Unknown writeback kind" }, { status: 400 });
    }
    if (path === "/try/haven/api") {
      const actor = await this.accounts.actor(request);
      if (request.method === "POST" && !actor.guest && !this.admitGraph("haven:" + actor.id))
        return Response.json({ error: "Take a short break and try again in a minute." }, { status: 429 });
      return routeHaven(request, this.env.STORE, actor);
    }
    if (path === "/try/garden/api") return gardenShard(request, this.state.storage, this.accounts, this.gardenModule);
    const notify = (actorIds: string[], event: unknown) =>
      notifyPrivateActors(this.env.STORE, actorIds, event, (p: Promise<unknown>) => this.state.waitUntil(p));
    if (path === pagesPath)
      return pagesResponse(
        request,
        this.state.storage,
        this.accounts,
        (id: string) => this.admitGraph("pages:" + id),
        notify,
      );
    if (path === peoplePath)
      return peopleResponse(
        request,
        this.state.storage,
        this.accounts,
        (id: string) => this.admitGraph("people:" + id),
        this.env.GRAPH,
        notify,
      );
    if (path === "/try/community/circles")
      return circleResponse(
        request,
        this.state.storage,
        await this.accounts.actor(request),
        (id: string) => this.admitGraph("circles:" + id),
        notify,
      );
    if (path === sessionPath)
      return saveSession(request, this.accounts, () =>
        this.admitGraph("save-login:" + (request.headers.get("x-save-admission") || "other")),
      );
    if (path === saveInternal) return serveSaves(this.state, this.env.STORE, request, this.env.GRAPH_BLOBS);
    if (path === savePath) return routeSaves(request, this.env.STORE, await saveActor(request, this.accounts));
    if (path === progressInternal)
      return serveProgress(this.state, this.env.STORE, request, () => this.admitGraph("progress"));
    if (path === progressPath) return routeProgress(request, this.env.STORE, await saveActor(request, this.accounts));
    if (path === runsInternal) return serveRuns(this.state, this.env, request);
    if (path === runsPath || path.startsWith(runsPath + "/"))
      return routeRuns(
        request,
        {
          ...runEnvironment(this.env, origin),
          resolveRomBytes: (req: {
            systemId?: string;
            cartridgeSha256?: string;
            cartridgeId?: string;
            appId?: string;
          }) => fetchPinnedVendoredRomBytes(req, this.env),
        },
        await this.accounts.actor(request),
        (id: string, max?: number) => this.admitGraph(id, max),
        {
          liveModule: this.liveModule,
          realmModule: this.realmModule,
          gardenModule: this.gardenModule,
          vmCoreModules: this.vmCoreModules ?? this.env.VM_CORE_MODULES,
        },
      );
    if (path === ramWatchPath || path.startsWith(ramWatchPath + "/")) return ramWatchResponse(request);
    if (path === "/try/player/profile") {
      const reqUrl = new URL(request.url);
      if (reqUrl.origin === "https://catalog.internal" && request.headers.get("x-private-session-lookup") === "1") {
        const info = await this.accounts.sessionInfo(request);
        return Response.json(
          info ? { id: info.id, sessionHash: info.sessionHash, expires: info.expires } : { id: null },
          { headers: { "cache-control": "private, no-store" } },
        );
      }
      if (reqUrl.origin === "https://catalog.internal" && request.headers.get("x-super-auth-lookup") === "1") {
        const actor = await this.accounts.actor(request);
        const rootAdmin =
          !actor.guest &&
          (actor.admin === true || this.accounts.isSuperRootAdmin(actor.id, this.env?.SUPER_ADMIN_EMAILS));
        return Response.json(
          { id: actor.guest ? null : actor.id, rootAdmin },
          { headers: { "cache-control": "private, no-store" } },
        );
      }
      const actor = await this.accounts.actor(request);
      return Response.json(
        !actor.guest && request.headers.get("accept") === "application/vnd.launchpad.badge+json"
          ? { id: actor.id, ...accountBadge(this.state.storage, actor.id) }
          : { id: actor.guest ? null : actor.id },
        { headers: { "cache-control": "private, no-store" } },
      );
    }
    if (path.startsWith("/internal/loomdeep/"))
      return serveRealm(this, this.state, this.env.STORE, request, this.realmModule);
    if (path === "/try/realms/api") {
      const actor = await this.accounts.actor(request);
      if (request.method === "POST" && !actor.guest && !this.admitGraph("realms:" + actor.id)) {
        return Response.json({ error: "Take a short break and try again in a minute." }, { status: 429 });
      }
      return routeRealm(request, this.env.STORE, actor);
    }
    if (path === "/try/league/api") {
      return leagueResponse(
        request,
        this.state.storage,
        await this.accounts.actor(request),
        (id: string) => this.admitGraph("league:" + id),
        runEnvironment(this.env, origin),
      );
    }
    if (path === "/try/store/auth") {
      const bucket = request.headers.get("x-auth-admission") || "other";
      // The rotating rate bucket is never a stable network identity.
      // Only a verified account can match a committed user decision.
      return this.accounts.handle(
        request,
        (max?: number) => this.admitGraph("auth:" + bucket, max),
        bucket,
        (actor: string | null) => accountSignInAllowed(this.accounts.sql, actor),
      );
    }
    if (new URL(request.url).pathname === "/try/graph/api") {
      if (new URL(request.url).searchParams.has("reference")) {
        return graphResponse(request, this.env, null, () =>
          this.admitGraph("catalog:" + (request.headers.get("x-catalog-bucket") || "anonymous")),
        );
      }
      return graphResponse(
        request,
        this.env,
        await this.accounts.actor(request),
        (id: string, max?: number, bytes?: number, maxBytes?: number) => this.admitGraph(id, max, bytes, maxBytes),
        (room: string) => this.state.waitUntil(notifyChat(this.env.STORE, room)),
        this.accounts.namespaces,
      );
    }
    // Explorer can invoke this object over its private binding after verifying
    // the owner. The public ingress constructs its own header allowlist.
    const curator = request.headers.get("x-explorer-curator");
    const bearer = !curator ? request.headers.get("authorization") : null;
    let actor;
    if (curator) actor = { id: curator, admin: true };
    else if (bearer) {
      try {
        actor = await authenticateStoreToken(this.state.storage, bearer);
      } catch (error: any) {
        return Response.json(
          { error: error?.message || "Invalid publisher token." },
          {
            status: error?.status || 401,
            headers: { "cache-control": "private, no-store", "x-content-type-options": "nosniff" },
          },
        );
      }
    } else {
      const sessionActor = await this.accounts.actor(request);
      const isRootAdmin =
        !sessionActor.guest && this.accounts.isSuperRootAdmin(sessionActor.id, this.env?.SUPER_ADMIN_EMAILS);
      actor = isRootAdmin ? { ...sessionActor, admin: true } : sessionActor;
    }
    const PLACEMENT_MUTATORS = new Set([
      "publish",
      "cabinet_move",
      "cabinet_sync",
      "cabinet_shuffle",
      "warehouse_shuffle",
      "cabinet_reroll",
    ]);
    let pendingSyncOp: string | null = null;
    if (this.env?.SUPER_WORLD) {
      if (request.method === "PUT") {
        pendingSyncOp = "publish";
      } else if (
        request.method === "POST" &&
        (request.headers.get("content-type") || "").toLowerCase().includes("application/json")
      ) {
        try {
          const peek: any = await request.clone().json();
          if (typeof peek?.op === "string") pendingSyncOp = peek.op;
        } catch {}
      }
    }
    const willSyncPlacement = Boolean(this.env?.SUPER_WORLD && pendingSyncOp && PLACEMENT_MUTATORS.has(pendingSyncOp));
    const beforeHistoryRowId = willSyncPlacement ? storeCatalog(this.state.storage).maxHistoryRowId() : 0;
    const response = await storeResponse(request, this.state.storage, actor, this.env.STARTER, this.env.PACKAGES, {
      graph: this.env.GRAPH,
      graphBlobs: this.env.GRAPH_BLOBS,
      compileService: createLiveCompileService(this.env),
      waitUntil: (p: Promise<unknown>) => this.state.waitUntil(p),
      admitOpen: (key: string) => this.admitGraph("store-open:" + key, 30),
    });
    if (response.ok && pendingSyncOp && this.env?.SUPER_WORLD) {
      const superNs = this.env.SUPER_WORLD;
      if (PLACEMENT_MUTATORS.has(pendingSyncOp)) {
        const replace =
          pendingSyncOp === "cabinet_reroll" ||
          pendingSyncOp === "cabinet_shuffle" ||
          pendingSyncOp === "warehouse_shuffle";
        const catalog = storeCatalog(this.state.storage);
        const placements = catalog.listPlacements().placements;
        const history = catalog.historyAfterRowId(beforeHistoryRowId, replace ? 2000 : 500);
        const syncTask = (async () => {
          try {
            const room = superNs.get(superNs.idFromName("official-v1"));
            await room.fetch(
              new Request("https://super.internal/internal/cabinets/sync", {
                method: "POST",
                headers: { "content-type": "application/json" },
                body: JSON.stringify({ placements, history, replace }),
              }),
            );
          } catch {}
        })();
        if (typeof this.state?.waitUntil === "function") this.state.waitUntil(syncTask);
        else await syncTask;
      } else if (pendingSyncOp === "arcade_layout") {
        const slots = storeCatalog(this.state.storage).getArcadeLayout().slots;
        const actorId = typeof actor?.id === "string" ? actor.id : "catalog";
        const syncTask = (async () => {
          try {
            const room = superNs.get(superNs.idFromName("official-v1"));
            await room.fetch(
              new Request("https://super.internal/internal/arcade-layout/sync", {
                method: "POST",
                headers: { "content-type": "application/json" },
                body: JSON.stringify({ slots, actor: actorId }),
              }),
            );
          } catch {}
        })();
        if (typeof this.state?.waitUntil === "function") this.state.waitUntil(syncTask);
        else await syncTask;
      }
    }
    if (!curator) response.headers.set("X-Launchpad-Accounts", "passkeys");
    return response;
  }
}

const EDGE_CACHEABLE_FAVICON_PATHS = new Set(["/favicon.ico", "/try/super/favicon.ico", "/try/player/favicon.ico"]);
export const EDGE_CACHEABLE_PUBLIC_PATHS = new Set(["/version", R2_MANIFEST_PATH, ...EDGE_CACHEABLE_FAVICON_PATHS]);

interface ExecutionContextLike {
  waitUntil?(promise: Promise<unknown>): void;
}

interface EdgeCacheLike {
  match(request: Request): Promise<Response | undefined>;
  put(request: Request, response: Response): Promise<void>;
}

function getEdgeCache(): EdgeCacheLike | null {
  const cache = (globalThis as { caches?: { default?: EdgeCacheLike } }).caches?.default;
  if (!cache || typeof cache.match !== "function" || typeof cache.put !== "function") return null;
  return cache;
}

export function appendServerTiming(headers: Headers, entries: string[]): void {
  const cleaned = entries.map((e) => e.trim()).filter(Boolean);
  if (cleaned.length === 0) return;
  const existing = headers.get("server-timing")?.trim();
  headers.set("server-timing", existing ? `${existing}, ${cleaned.join(", ")}` : cleaned.join(", "));
}

function applyResponseHeaders(
  response: Response,
  opts: { computeMs: number; catalogMs?: number; release?: string; edgeCacheStatus?: "HIT" | "MISS" | "BYPASS" },
): Response {
  if (response.status === 101) return response;
  const timingEntry = `compute;dur=${Math.max(0, opts.computeMs).toFixed(2)}`;
  const entries = [timingEntry];
  if (opts.catalogMs !== undefined) entries.push(`catalog;dur=${Math.max(0, opts.catalogMs).toFixed(2)}`);
  if (opts.release && /^[a-f0-9]{40}$/i.test(opts.release)) {
    entries.push(`id-release;desc="${opts.release}"`);
  }
  return withTimingEntries(response, entries, opts.edgeCacheStatus);
}

function withTimingEntries(response: Response, entries: string[], edgeStatus?: string): Response {
  const apply = (headers: Headers) => {
    appendServerTiming(headers, entries);
    if (edgeStatus) headers.set("x-id-edge-cache", edgeStatus);
  };
  try {
    apply(response.headers);
    return response;
  } catch {
    const headers = new Headers(response.headers);
    apply(headers);
    const nullBody = response.status === 204 || response.status === 205 || response.status === 304;
    return new Response(nullBody ? null : response.body, {
      status: response.status,
      statusText: response.statusText,
      headers,
    });
  }
}

export function isEdgeCacheableRequest(request: Request, url: URL): boolean {
  if (!EDGE_CACHEABLE_PUBLIC_PATHS.has(url.pathname) && !weightVersion(url)) return false;
  if (request.method !== "GET") return false;
  if (url.search !== "") return false;
  if (request.headers.has("cookie")) return false;
  if (request.headers.has("authorization")) return false;
  if (request.headers.has("range")) return false;
  return true;
}

export function isEdgeCacheableResponse(response: Response): boolean {
  if (response.status !== 200 && response.status !== 204) return false;
  if (response.headers.has("set-cookie")) return false;
  const vary = response.headers.get("vary");
  if (vary) {
    const tokens = vary.split(",").map((t) => t.trim().toLowerCase());
    if (tokens.some((t) => t === "*" || t === "cookie" || t === "authorization")) return false;
  }
  const cacheControl = response.headers.get("cache-control");
  if (cacheControl) {
    const directives = cacheControl.split(",").map((d) => d.trim().toLowerCase().split("=")[0].trim());
    if (directives.some((d) => d === "private" || d === "no-store" || d === "no-cache")) return false;
  }
  return true;
}

function edgeCacheKey(url: URL, versionScope?: string): Request {
  const keyUrl = versionScope
    ? `${url.origin}${url.pathname}?__idv=${encodeURIComponent(versionScope)}`
    : `${url.origin}${url.pathname}`;
  return new Request(keyUrl, { method: "GET" });
}

export async function withPublicEdgeCache(
  request: Request,
  url: URL,
  producer: () => Promise<Response> | Response,
  ctx?: ExecutionContextLike,
  versionScope?: string,
): Promise<{ response: Response; status: "HIT" | "MISS" | "BYPASS" }> {
  const cache = isEdgeCacheableRequest(request, url) ? getEdgeCache() : null;
  if (!cache) {
    return { response: await producer(), status: "BYPASS" };
  }
  const cacheKey = edgeCacheKey(url, versionScope);
  let cached: Response | undefined;
  try {
    cached = await cache.match(cacheKey);
  } catch {
    cached = undefined;
  }
  if (cached && isEdgeCacheableResponse(cached)) {
    return { response: cached, status: "HIT" };
  }
  const fresh = await producer();
  if (!isEdgeCacheableResponse(fresh)) {
    return { response: fresh, status: "BYPASS" };
  }
  let toStore: Response | null = null;
  try {
    const clone = fresh.clone();
    const storeHeaders = new Headers(clone.headers);
    storeHeaders.delete("x-id-edge-cache");
    storeHeaders.delete("server-timing");
    const nullBody = clone.status === 204 || clone.status === 205 || clone.status === 304;
    toStore = new Response(nullBody ? null : clone.body, {
      status: clone.status,
      statusText: clone.statusText,
      headers: storeHeaders,
    });
  } catch {
    toStore = null;
  }
  if (toStore) {
    const putPromise = Promise.resolve()
      .then(() => cache.put(cacheKey, toStore!))
      .catch(() => {});
    if (ctx && typeof ctx.waitUntil === "function") {
      ctx.waitUntil(putPromise);
    } else {
      await putPromise;
    }
  }
  return { response: fresh, status: "MISS" };
}

export function observedQueueAge(messages: readonly unknown[], now: number) {
  let count = 0;
  let total = 0;
  let max = 0;
  for (const message of messages) {
    const stamp = (message as { timestamp?: Date } | null)?.timestamp;
    if (!(stamp instanceof Date)) continue;
    const age = now - stamp.getTime();
    if (!Number.isFinite(age) || age < 0) continue;
    count++;
    total += age;
    max = Math.max(max, age);
  }
  return { count, queueMeanMs: count ? total / count : null, queueMaxMs: count ? max : null };
}

export default {
  scheduled: scheduledPrimary,
  async fetch(request: Request, env: Env, ctx?: ExecutionContextLike): Promise<Response> {
    const reqStart = performance.now();
    const url = new URL(request.url);
    if (url.pathname === "/private/mail-panel.js" && request.method === "GET") {
      // Suspended and unconfigured readers have no private service to poll.
      // Never serialize a grant or vary the public script by account.
      let enabled = false;
      if (url.origin === env.RUN_ISSUER_ORIGIN && env.MAIL_NOTIFICATION_GRANTS) {
        try {
          enabled = reviewedGrants(env).some((grant: { expiresAt: number }) => grant.expiresAt > Date.now());
        } catch {
          // Invalid or ambiguous configuration stays disabled.
        }
      }
      return mailPanelScript(enabled);
    }
    if (url.pathname === notificationPath) return routeNotifications(request, env);
    if (url.pathname === mailReceiptPath || url.pathname === internalPrimary || url.pathname === primaryMaintenancePath)
      return new Response(null, { status: 404 });
    let catalogMs: number | undefined;
    const finish = (response: Response, edgeCacheStatus?: "HIT" | "MISS" | "BYPASS") =>
      applyResponseHeaders(response, {
        computeMs: performance.now() - reqStart,
        catalogMs,
        edgeCacheStatus,
        release: env.VERSION,
      });

    if (url.pathname.startsWith(weightsPath)) {
      const error = checkWeightRequest(request);
      if (error) return finish(error);
      const { response, status } = await withPublicEdgeCache(
        request,
        url,
        () => env.STORE.get(env.STORE.idFromName("catalog")).fetch(new Request(url.href, { method: request.method })),
        ctx,
      );
      return finish(response, status);
    }

    if (["GET", "HEAD"].includes(request.method) && EDGE_CACHEABLE_FAVICON_PATHS.has(url.pathname)) {
      const { response, status } = await withPublicEdgeCache(
        request,
        url,
        () =>
          new Response(null, {
            status: 204,
            headers: {
              "cache-control": "public, max-age=86400",
              "referrer-policy": "no-referrer",
              "x-content-type-options": "nosniff",
            },
          }),
        ctx,
      );
      return finish(response, status);
    }
    if (url.pathname === "/version") {
      const { response, status } = await withPublicEdgeCache(
        request,
        url,
        () =>
          Response.json(
            { version: env.VERSION || "local" },
            {
              headers: {
                ...(env.SUPER_JOBS && env.SUPER_JOBS_DLQ ? { "x-id-queue-probe": PROBE } : {}),
                "cache-control": "public, max-age=30, stale-while-revalidate=60",
                "x-content-type-options": "nosniff",
              },
            },
          ),
        ctx,
        env.VERSION || "local",
      );
      return finish(response, status);
    }
    if (url.pathname === R2_MANIFEST_PATH) {
      if (!["GET", "HEAD"].includes(request.method)) return finish(new Response(null, { status: 405 }), "BYPASS");
      const { response, status } = await withPublicEdgeCache(
        request,
        url,
        () => {
          try {
            const manifest = buildR2CdnManifest(env);
            const body = JSON.stringify(manifest);
            const headers = r2CacheHeaders({
              visibility: "public",
              contentType: "application/json; charset=utf-8",
            });
            return new Response(request.method === "HEAD" ? null : body, { status: 200, headers });
          } catch (err: any) {
            return Response.json(
              { error: err?.code || "manifest_unavailable", message: err?.message || "Invalid CDN configuration." },
              { status: err?.status || 500, headers: r2CacheHeaders({ visibility: "private" }) },
            );
          }
        },
        ctx,
        env.VERSION || "local",
      );
      return finish(response, status);
    }

    const inner = async (): Promise<Response> => {
      if (url.pathname.startsWith(validatorsPath)) return validatorResponse(request, env.PACKAGES);
      if (url.pathname === "/.well-known/assetlinks.json" && ["GET", "HEAD"].includes(request.method)) {
        // Only the production application and its pinned signing certificate.
        return Response.json(
          [
            {
              relation: ["delegate_permission/common.handle_all_urls"],
              target: {
                namespace: "android_app",
                package_name: "today.developing.id.launchpad",
                sha256_cert_fingerprints: [
                  "9F:01:E7:29:F5:6F:FC:9C:BC:5B:DF:5C:9E:B6:16:C6:6A:99:D2:CA:7D:1D:B7:E8:7D:8D:F9:22:6E:87:DB:A5",
                ],
              },
            },
          ],
          { headers: { "cache-control": "public, max-age=3600", "x-content-type-options": "nosniff" } },
        );
      }
      const signedIn = /(?:^|;\s*)__Host-launchpad=[a-f0-9]{64}(?:;|$)/.test(request.headers.get("cookie") || "");
      if (url.pathname === "/api/super/world") {
        if (
          request.headers.get("Origin") !== url.origin ||
          request.headers.get("Upgrade")?.toLowerCase() !== "websocket"
        )
          return superRequest(request, env, null);
        let actor = null;
        let rootAdmin = false;
        if (signedIn) {
          const profile = await env.STORE.get(env.STORE.idFromName("catalog")).fetch(
            new Request("https://catalog.internal/try/player/profile", {
              headers: { cookie: request.headers.get("cookie")!, "x-super-auth-lookup": "1" },
            }),
          );
          const data = await profile.json<{ id: string | null; rootAdmin?: boolean }>();
          actor = data.id;
          rootAdmin = data.rootAdmin === true;
        }
        return superRequest(request, env, actor, { rootAdmin });
      }
      if (url.pathname === chatPath) {
        const headers = new Headers(request.headers);
        const client = request.headers.get("cf-connecting-ip") || "local";
        const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode("chat:" + client)));
        headers.set("x-chat-bucket", Array.from(hash.slice(0, 12), (b) => b.toString(16).padStart(2, "0")).join(""));
        return routeChat(new Request(request, { headers }), env.STORE);
      }
      if (url.pathname === livePath) return routeLive(request, env.STORE);
      if (url.pathname === pairRelayPath) return routePairRelay(request, env.STORE);
      if (url.pathname === privateStreamPath) return routePrivateStream(request, env.STORE);
      if (url.pathname === reachPath) return routeReach(request, env.STORE);
      if (url.pathname === "/try/garden/api") return gardenResponse(request, env.STORE);
      if (url.pathname === "/try/player/profile") {
        if (request.method !== "GET") return new Response(null, { status: 405 });
        if (!signedIn) return Response.json({ id: null }, { headers: { "cache-control": "no-store" } });
      }
      if (url.pathname === "/") return Response.redirect(new URL("/try/store/" + url.search, url), 302);
      if (url.pathname === "/.well-known/id-graph" && request.method === "GET")
        return Response.json(
          {
            version: 1,
            visibility: "public",
            endpoint: new URL("/try/graph/api", url).href,
            rankingWeights: new URL(weightsPath, url).href,
            gameRooms: new URL(roomPath, url).href,
            replays: replayRoutes(url.origin, env.RUN_ISSUER_ORIGIN),
            rooms: { links: "links", chat: "chat", forum: "forum", collections: "connections", sprites: "sprites" },
            feeds: ["recent", "forum", "chat", "links", "connections", "room", "target"],
            feedPage: { max: 50, cursors: ["before", "after"], signedIn: ["mine"] },
            search: true,
            searchQuery: "q",
            roomQueries: [
              "topics",
              "thread",
              "before",
              "after",
              "limit",
              "details",
              "target",
              "category",
              "images",
              "quoting",
              "q",
            ],
            sprites: {
              editor: new URL("/try/sprites/", url).href,
              sdk: new URL("/try/sprites/sdk.mjs", url).href,
              reference: new URL("/try/graph/api?room=sprites&reference=1", url).href,
              filters: ["sprite", "name", "slot", "sha256", "q", "origin", "width", "height", "frames"],
              maxBytes: 1048576,
            },
            formats: ["id.graph-pack/v1", "id.graph-pack/v2"],
            activity: { schema: "id.public-action/v1", queries: ["pull", "actionsFor", "verb", "activity"] },
            modules: {
              embed: "/try/community/embed.mjs",
              objects: "/try/community/objects.mjs",
              replica: "/try/community/replica.mjs",
            },
            publication: "launchpad-session",
          },
          { headers: { "Access-Control-Allow-Origin": "*" } },
        );
      if (url.pathname.startsWith(R2_SIGNED_PREFIX)) {
        const verified = await verifySignedR2Request(request, env.R2_SIGNED_URL_SECRET);
        if (!verified.ok) {
          return Response.json(
            { error: verified.error },
            { status: verified.status, headers: r2CacheHeaders({ visibility: "private" }) },
          );
        }
        const bucket = verified.kind === "package" ? env.PACKAGES : env.GRAPH_BLOBS;
        if (!bucket) {
          return Response.json(
            { error: "bucket_unavailable" },
            { status: 503, headers: r2CacheHeaders({ visibility: "private" }) },
          );
        }
        const isHead = request.method === "HEAD";
        const obj =
          isHead && typeof bucket.head === "function"
            ? await bucket.head(verified.key)
            : await bucket.get(verified.key);
        if (!obj || (!isHead && !("body" in obj && obj.body))) {
          return Response.json(
            { error: "not_found" },
            { status: 404, headers: r2CacheHeaders({ visibility: "private" }) },
          );
        }
        if (isHead && "body" in obj && obj.body && typeof obj.body.cancel === "function") {
          await obj.body.cancel().catch(() => {});
        }
        const headers = r2CacheHeaders({
          visibility: "private",
          contentType: verified.kind === "run" ? "application/json; charset=utf-8" : "application/octet-stream",
          filename: verified.key.split("/").pop() || "download",
        });
        if (typeof obj.size === "number") headers["content-length"] = String(obj.size);
        return new Response(isHead ? null : (obj as R2ObjectBody).body, { status: 200, headers });
      }
      if (url.pathname.startsWith(R2_PUBLIC_RUN_PREFIX)) {
        if (!["GET", "HEAD"].includes(request.method)) return new Response(null, { status: 405 });
        const runId = url.pathname.slice(R2_PUBLIC_RUN_PREFIX.length);
        const paramKeys = [...url.searchParams.keys()];
        const digest = url.searchParams.get("digest") ?? "";
        if (
          !/^[a-zA-Z0-9_-]{8,128}$/.test(runId) ||
          paramKeys.length !== 1 ||
          url.searchParams.getAll("digest").length !== 1 ||
          !/^[a-f0-9]{64}$/.test(digest)
        ) {
          return Response.json(
            { error: "invalid_request" },
            { status: 400, headers: r2CacheHeaders({ visibility: "private" }) },
          );
        }
        const internalReq = new Request(new URL(`${runsPath}/${runId}?format=json`, url).href, { method: "GET" });
        const runRes = await routeRuns(internalReq, env, null);
        if (!runRes.ok) {
          return Response.json(
            { error: runRes.status === 404 ? "not_found" : "run_unavailable" },
            { status: runRes.status, headers: r2CacheHeaders({ visibility: "private" }) },
          );
        }
        const bytes = new Uint8Array(await runRes.arrayBuffer());
        const actualDigest = r2Hex(await crypto.subtle.digest("SHA-256", bytes));
        if (actualDigest !== digest) {
          return Response.json(
            { error: "digest_mismatch" },
            { status: 409, headers: r2CacheHeaders({ visibility: "private" }) },
          );
        }
        const contentId = `sha256-${actualDigest}`;
        // Public runs can be deleted or FIFO-evicted from runs_public, so cap caching at
        // 300s must-revalidate (matching revocable publication semantics in public-plane-do.ts).
        // Reserve 1-year `immutable` strictly for permanent content-addressed blobs.
        const headers = r2CacheHeaders({
          visibility: "public",
          contentId,
          contentType: "application/json; charset=utf-8",
        });
        headers["cache-control"] = "public, max-age=300, must-revalidate";
        headers["access-control-allow-origin"] = "*";
        headers["content-length"] = String(bytes.byteLength);
        if (ifNoneMatchHit(request.headers.get("if-none-match"), headers.etag)) {
          const notModifiedHeaders = { ...headers };
          delete notModifiedHeaders["content-length"];
          delete notModifiedHeaders["content-type"];
          return new Response(null, { status: 304, headers: notModifiedHeaders });
        }
        return new Response(request.method === "HEAD" ? null : bytes, { status: 200, headers });
      }
      if (url.pathname === "/try/sprites/kenney.png") return kenneyThumbnail(request, env);
      // Anonymous reads bypass the global catalog actor.
      if (url.pathname === "/try/graph/api" && request.method === "GET" && !signedIn)
        return graphResponse(request, env);
      if (
        request.method === "GET" &&
        !signedIn &&
        (url.pathname === runsPath || url.pathname.startsWith(runsPath + "/")) &&
        url.searchParams.get("mine") !== "1"
      )
        return routeRuns(request, env, null);
      if (url.pathname === "/try/haven/api" && !signedIn) return routeHaven(request, env.STORE, null);
      if (url.pathname === "/try/realms/api" && !signedIn) return routeRealm(request, env.STORE, null);
      if (url.pathname === deployProvenancePath) {
        return handleDeployProvenance(request, env, url);
      }
      if (url.pathname === rocOpsProvenancePath) {
        return handleRocOpsProvenance(request, env, url);
      }
      if (url.pathname === packagedProvenancePath) {
        return handlePackagedProvenance(request, env, url);
      }
      if (url.pathname === ramWatchPath || url.pathname.startsWith(ramWatchPath + "/")) {
        return ramWatchResponse(request);
      }
      if (url.pathname === "/try/store/api/semantic") {
        return semanticSearchResponse(request, env, { ctx });
      }
      if (url.pathname === "/try/store/api/atlas") {
        const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff" };
        const current = async () => {
          if (!signedIn) return null;
          const profile = await env.STORE.get(env.STORE.idFromName("catalog")).fetch(
            new Request("https://catalog.internal/try/player/profile", {
              headers: { cookie: request.headers.get("cookie")! },
            }),
          );
          if (!profile.ok) throw Error("Atlas profile unavailable");
          const info = await profile.json<{ id: string | null }>();
          return typeof info?.id === "string" && info.id ? info.id : null;
        };
        try {
          const id = await current();
          const result = await atlasSearchResponse(request, env, id ? { id, guest: false } : null);
          if (!id || !result.ok) return result;
          // A linked identity can change without the session cookie changing.
          // Recheck at delivery, after the full upstream body has arrived.
          const active = await current();
          if (!active) return Response.json({ results: [], authenticated: false }, { status: 401, headers });
          if (active !== id) return Response.json({ results: [], error: "account_changed" }, { status: 409, headers });
          return result;
        } catch {
          return Response.json({ results: [], unavailable: true }, { status: 503, headers });
        }
      }
      if (
        url.pathname === roomPath ||
        url.pathname === keysPath ||
        url.pathname === playerKeysPath ||
        url.pathname.startsWith(evidencePath) ||
        url.pathname === runsPath ||
        url.pathname.startsWith(runsPath + "/") ||
        [
          progressPath,
          savePath,
          sessionPath,
          "/try/community/circles",
          peoplePath,
          pagesPath,
          "/try/haven/api",
          "/try/player/profile",
          "/try/store/api",
          "/try/store/auth",
          "/try/graph/api",
          "/try/realms/api",
          "/try/league/api",
        ].includes(url.pathname)
      ) {
        const headers = new Headers();
        for (const key of ["content-type", "content-length", "cookie", "origin", "accept"]) {
          const value = request.headers.get(key);
          if (value) headers.set(key, value);
        }
        if (
          (url.pathname === runsPath ||
            url.pathname.startsWith(runsPath + "/") ||
            url.pathname.startsWith(evidencePath)) &&
          request.headers.has("x-id-viewer")
        ) {
          headers.set("x-id-viewer", request.headers.get("x-id-viewer")!);
        }
        if (url.pathname === "/try/store/api" && request.headers.has("authorization")) {
          const auth = request.headers.get("authorization");
          if (!auth || !/^Bearer idp_[a-f0-9]{64}$/.test(auth)) {
            return Response.json(
              { error: "Invalid publisher token." },
              { status: 401, headers: { "cache-control": "private, no-store", "x-content-type-options": "nosniff" } },
            );
          }
          headers.set("authorization", auth);
        }
        if (url.pathname === "/try/store/api" && request.method === "POST") {
          const minute = Math.floor(Date.now() / 60000);
          const key = new TextEncoder().encode(
            minute + ":store:" + (request.headers.get("cf-connecting-ip") || "anonymous"),
          );
          const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", key));
          headers.set(
            "x-catalog-bucket",
            Array.from(digest.slice(0, 12), (b) => b.toString(16).padStart(2, "0")).join(""),
          );
        }
        if (url.pathname === savePath) {
          const command = request.headers.get("x-id-save");
          if (command && command.length <= 8192) headers.set("x-id-save", command);
          if (request.headers.get("sec-fetch-site") === "same-origin") {
            headers.set("sec-fetch-site", "same-origin");
          }
          if (request.headers.has("range")) {
            const range = request.headers.get("range")!;
            headers.set("range", range.length <= 256 ? range : "invalid");
          }
          if (request.headers.has("if-range")) {
            const ifRange = request.headers.get("if-range")!;
            headers.set("if-range", ifRange.length <= 256 ? ifRange : "invalid");
          }
        }
        if (url.pathname === sessionPath) {
          const client = Math.floor(Date.now() / 60000) + ":" + (request.headers.get("cf-connecting-ip") || "local");
          const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(client));
          headers.set("x-save-admission", Array.from(new Uint8Array(hash, 0, 12)).join("."));
        }
        if (url.pathname === "/try/store/auth") {
          const site = request.headers.get("sec-fetch-site");
          if (site) headers.set("sec-fetch-site", site);
          if (/^Dalvik[/]/.test(request.headers.get("user-agent") || "")) headers.set("user-agent", "Dalvik/legacy");
          const client =
            Math.floor(Date.now() / 60000) + ":auth:" + (request.headers.get("cf-connecting-ip") || "local");
          const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(client));
          headers.set("x-auth-admission", Array.from(new Uint8Array(hash, 0, 12)).join("."));
        }
        if (url.pathname === "/try/graph/api") {
          if (request.method === "POST" && request.headers.has("x-id-viewer")) {
            headers.set("x-id-viewer", request.headers.get("x-id-viewer")!);
          }
          if (request.method === "GET" || request.method === "HEAD") {
            if (request.headers.has("range")) {
              const range = request.headers.get("range")!;
              headers.set("range", range.length <= 256 ? range : "invalid");
            }
            if (request.headers.has("if-range")) {
              const ifRange = request.headers.get("if-range")!;
              headers.set("if-range", ifRange.length <= 256 ? ifRange : "invalid");
            }
          }
          if (request.headers.has("x-graph-epoch")) {
            const epoch = request.headers.get("x-graph-epoch")!;
            headers.set("x-graph-epoch", epoch.length <= 64 ? epoch : "invalid");
          }
        }
        if (url.pathname === "/try/haven/api") {
          const view = request.headers.get("x-haven-view");
          if (view && view.length <= 96) headers.set("x-haven-view", view);
        }
        if ((url.pathname === "/try/realms/api" || url.pathname === "/try/haven/api") && request.method === "GET") {
          const tag = request.headers.get("if-none-match");
          if (tag && tag.length <= 128) headers.set("if-none-match", tag);
        }
        if (url.pathname === "/try/graph/api" && url.searchParams.has("reference")) {
          // Rebuild the private admission key at the trusted edge. Never store
          // client IPs or accept the caller's forwarding headers.
          const minute = Math.floor(Date.now() / 60000);
          const key = new TextEncoder().encode(minute + ":" + (request.headers.get("cf-connecting-ip") || "anonymous"));
          const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", key));
          headers.set(
            "x-catalog-bucket",
            Array.from(digest.slice(0, 12), (b) => b.toString(16).padStart(2, "0")).join(""),
          );
        }
        // Measure the catalog actor round trip, not its CPU time.
        const catalogStart = performance.now();
        const response = await env.STORE.get(env.STORE.idFromName("catalog")).fetch(new Request(request, { headers }));
        catalogMs = performance.now() - catalogStart;
        return response;
      }
      if (url.pathname.startsWith("/try/") || url.pathname === "/try") {
        const result = await starterResponse(request, env.STARTER);
        if (url.pathname === "/try/media/resize" || url.pathname.startsWith("/try/store/media/")) {
          return result;
        }
        // Super caches only an unpersonalized shell. It loads its account on the live origin.
        if (url.pathname.startsWith("/try/super/")) {
          const isSuperHtml =
            result.ok &&
            (request.method === "GET" || request.method === "HEAD") &&
            (result.headers.get("content-type")?.startsWith("text/html") ?? false);
          if (!isSuperHtml) return result;
          // Preserve unpersonalized caching contract: no env.STORE lookup, no Vary: Cookie/Authorization,
          // no Cache-Control rewrite, and keep style-src 'self' strictly intact.
          const superHeaders = new Headers(result.headers);
          const superCsp = superHeaders.get("content-security-policy");
          const nextSuperCsp = superCsp ? appendManifestSrcCsp(superCsp) : superCsp;
          if (superCsp && nextSuperCsp && nextSuperCsp !== superCsp) {
            superHeaders.set("content-security-policy", nextSuperCsp);
          }
          const superSkipsManifest = hasManifestNone(nextSuperCsp);
          let superHasManifest = false;
          let superMetaManifestNone = false;
          const superRewrite = new HTMLRewriter()
            .on("meta[http-equiv]", {
              element(el) {
                if (el.getAttribute("http-equiv")?.toLowerCase() === "content-security-policy") {
                  if (hasManifestNone(el.getAttribute("content"))) superMetaManifestNone = true;
                }
              },
            })
            .on("link[rel]", {
              element(el) {
                if ((el.getAttribute("rel") ?? "").toLowerCase().split(/\s+/).includes("manifest")) {
                  superHasManifest = true;
                }
              },
            })
            .on("body", {
              element(el) {
                el.setAttribute("data-people", "1");
                el.setAttribute("data-private-saves", "1");
                el.setAttribute("data-shell-mode", "super");
              },
            })
            .on("head", {
              element(el) {
                el.append(
                  '<link rel="stylesheet" href="/try/community/appearance.css">' +
                    '<link rel="stylesheet" href="/try/community/shell.css">' +
                    '<script type="module" blocking="render" src="/try/community/appearance.mjs"></script>' +
                    '<script type="module" src="/try/community/shell.mjs"></script>',
                  { html: true },
                );
                el.onEndTag((end) => {
                  if (!superHasManifest && !superSkipsManifest && !superMetaManifestNone) {
                    end.before('<link rel="manifest" href="/try/store/manifest.webmanifest">', { html: true });
                  }
                });
              },
            });
          return superRewrite.transform(
            new Response(result.body, {
              status: result.status,
              statusText: result.statusText,
              headers: superHeaders,
            }),
          );
        }
        const isHtml = result.headers.get("content-type")?.startsWith("text/html");
        if (!result.ok || (request.method !== "GET" && request.method !== "HEAD") || !isHtml) {
          if (
            result.ok &&
            (request.method === "GET" || request.method === "HEAD") &&
            !isHtml &&
            !url.pathname.endsWith(".download")
          ) {
            const headers = new Headers(result.headers);
            if (url.pathname === "/try/store/sw.js") {
              headers.set("Content-Type", "text/javascript");
              headers.set("Cache-Control", "no-cache");
              headers.set("Service-Worker-Allowed", "/try/");
            } else if (url.pathname === "/try/player/cabinet-sw.js") {
              headers.set("Content-Type", "text/javascript");
              headers.set("Cache-Control", "no-cache");
            } else if (url.pathname === "/try/store/manifest.webmanifest") {
              headers.set("Content-Type", "application/manifest+json");
              headers.set("Cache-Control", "public, max-age=300, stale-while-revalidate=86400");
            } else if (url.pathname === "/try/store/icon.svg") {
              headers.set("Content-Type", "image/svg+xml");
              headers.set("Cache-Control", "public, max-age=86400");
            } else if (
              /^\/try\/(?:store|community|player|reach|live|system|platforms|warehouse-sim)\/.+\.(?:mjs|js|css)$/i.test(
                url.pathname,
              )
            ) {
              // Unversioned entrypoints change with the HTML and Worker APIs.
              // Revalidate before use instead of serving stale UI across a release.
              headers.set("Cache-Control", "no-cache");
            } else if (
              url.pathname === "/try/src/board-specs.mjs" ||
              url.pathname === "/try/src/vendored-cartridges.json" ||
              url.pathname === "/try/player/catalog.json" ||
              /^\/try\/player\/apps\/[a-z0-9_-]+-web\.wasm$/.test(url.pathname)
            ) {
              // These mutable URLs change together during a release.
              headers.set("Cache-Control", "no-cache");
            } else if (/\.(?:mjs|js|css|wasm|json|png|svg|woff2)$/i.test(url.pathname)) {
              headers.set("Cache-Control", "public, max-age=300, stale-while-revalidate=86400");
            }
            return new Response(result.body, { status: result.status, statusText: result.statusText, headers });
          }
          return result;
        }
        // Only inject on the public deployment. Neither static exports nor the
        // Access-protected Explorer inherit Launchpad networking.
        // The Everyday asset is also used by the private Explorer. Its full
        // workspace routes have no backing service on public Launchpad.
        const everyday = url.pathname === "/try/";
        const shortcuts = new Map([
          ["/files", "/try/player/?app=file-explorer"],
          ["/vault/editor", "/try/player/?app=vault"],
          ["/obsidian/editor", "/try/player/?app=vault"],
          ["/apps/graph", "/try/graph/"],
        ]);
        // Decide the namespace on the server before any synchronous game reads.
        // Skip static, redirected, public graph, peer and explicitly local pages.
        const noOverride = !hasOverride(url.searchParams);
        // Only trim the surrounding launcher in the dedicated arcade view.
        // Keep saves, socket policies, league scoring and identity unchanged.
        const cabinet =
          noOverride &&
          url.searchParams.get("cabinet") === "1" &&
          /^\/try\/(?:player|live(?:\/races)?|reach|haven|realms|flight|tables|crew|signal|warehouse-sim|system(?:\/[a-z0-9-]+(?:\/cart\/[a-z0-9-]+)?)?)\/(?:index\.html)?$/.test(
            url.pathname,
          );
        const isStorePath = (p: string) => /^\/try\/store(?:\/(?:index\.html)?)?$/.test(p);
        const rewrite = new HTMLRewriter().on("a[href]", {
          element(el) {
            const href = el.getAttribute("href");
            if (!href || href.startsWith("#")) return;
            const target = everyday ? (shortcuts.get(href) ?? href) : href;
            const dest = new URL(target, url);
            if (dest.origin !== url.origin) return;
            if (dest.pathname === "/" && url.pathname !== "/try/store/") {
              dest.pathname = "/try/store/";
              if (everyday && !el.hasAttribute("class")) el.setInnerContent("Open Launchpad ↗");
            }
            if (isStorePath(dest.pathname) && !isStorePath(url.pathname)) {
              // Preserve same-tab navigation back to Launchpad on top-level pages.
              // Inside cabinet iframes, navigate the top frame because /try/store/ sends frame-ancestors 'none'.
              el.setAttribute("href", withTarget(dest.href, url));
              if (cabinet) el.setAttribute("target", "_top");
            } else if (dest.pathname.startsWith("/try/")) {
              el.setAttribute("href", withTarget(target, url));
            }
          },
        });
        if (cabinet)
          rewrite.on("body", {
            element(el) {
              el.setAttribute("data-cabinet", "1");
            },
          });
        const saves =
          noOverride &&
          /^\/try\/(?:(?:store|sprites|player|flight|tables|crew|signal|live(?:\/races)?|reach|haven|realms)\/(?:index\.html)?|realms\/(?:hollow|expedition)(?:\.html)?|index\.html)?$/.test(
            url.pathname,
          );
        if (noOverride) {
          // A few hosts omit <head>. Their charset still precedes the app module.
          const themeScript = '<script type="module" blocking="render" src="/try/community/appearance.mjs"></script>';
          const themeStyle = '<link rel="stylesheet" href="/try/community/appearance.css">';
          let hasHead = false;
          rewrite.on("head", {
            element(el) {
              hasHead = true;
              el.append(themeStyle, { html: true });
            },
          });
          rewrite.on("meta[charset]", {
            element(el) {
              el.after((hasHead ? "" : themeStyle) + themeScript, { html: true });
            },
          });
        }
        if (saves) {
          let scope = "device";
          if (signedIn) {
            // Only the actual account session selects the active ID. Never send
            // bearer cookies or keys to assets or put them in the document.
            const profile = await env.STORE.get(env.STORE.idFromName("catalog")).fetch(
              new Request(new URL("/try/player/profile", url), { headers: { cookie: request.headers.get("cookie")! } }),
            );
            const { id } = await profile.json<{ id: string | null }>();
            if (id) scope = id;
          }
          result.headers.set("Cache-Control", "private, no-store");
          rewrite.on("body", {
            element(el) {
              el.setAttribute("data-private-saves", scope);
            },
          });
          // Some valid documents omit the head tags, including Driftline.
          // Every staged host declares a charset before its app module.
          rewrite.on("meta[charset]", {
            element(el) {
              el.after(
                '<link rel="stylesheet" href="/try/community/private-saves.css">' +
                  '<script type="module" src="/try/community/private-saves.mjs"></script>',
                { html: true },
              );
            },
          });
        }
        // A tool with local-only collaboration capabilities cannot fetch
        // discussions. Keep its ordinary link without mounting a broken
        // network panel or starting subscriptions while editing local data.
        let localOnly = false;
        let metaManifestNone = false;
        rewrite.on("meta[http-equiv]", {
          element(el) {
            if (el.getAttribute("http-equiv")?.toLowerCase() === "content-security-policy") {
              const content = el.getAttribute("content") ?? "";
              if (hasManifestNone(content)) metaManifestNone = true;
              if (/(?:^|;)\s*connect-src\s+'none'\s*(?:;|$)/i.test(content)) {
                localOnly = true;
                if (saves && /^\/try\/(?:crew|tables)\/(?:index\.html)?$/.test(url.pathname))
                  el.setAttribute("content", content.replace(/connect-src\s+'none'/i, "connect-src 'self'"));
              }
            }
          },
        });
        if (!hasOverride(url.searchParams))
          rewrite.on("body", {
            element(el) {
              if (!localOnly) {
                el.setAttribute("data-public-activity", "");
                el.setAttribute("data-people", "");
              }
            },
          });
        if (noOverride)
          rewrite.on("meta[charset]", {
            element(el) {
              el.after('<link rel="stylesheet" href="/try/community/people.css">', { html: true });
            },
          });
        if (everyday) {
          rewrite.on("noscript", {
            element(el) {
              el.setInnerContent("Enable JavaScript to use these apps.");
            },
          });
          rewrite.on("#hosted-note", {
            element(el) {
              const href = (path: string) => withTarget(path, url).replaceAll("&", "&amp;");
              el.setInnerContent(
                `Open the <a href="${href("/try/player/?app=file-explorer")}">file browser</a>, ` +
                  `<a href="${href("/try/player/?app=vault")}">notes</a> or ` +
                  `<a href="${href("/try/graph/")}">connection map</a> in your browser. ` +
                  `Your work is cached locally for fast offline access and syncs to Cloudflare when you sign in to Launchpad.`,
                { html: true },
              );
            },
          });
        }
        const path = url.pathname.slice(5).split("/").filter(Boolean);
        const room = path[0] === "graph" ? "connections" : path[0] === "services" ? path[1] : path[0];
        if (room === "store" && !hasOverride(url.searchParams))
          rewrite.on("#notice", {
            element(el) {
              el.before(
                '<nav class="graph-links" aria-label="Public graph">' +
                  '<a href="/try/super/">Super</a>' +
                  '<a href="/try/pages/">Pages</a><a href="/try/community/">My profile</a>' +
                  '<a href="/try/store/?appearance=1" data-id-appearance>Appearance</a>' +
                  '<a href="/try/reach/">Aurora Reach</a><a href="/try/sprites/">Sprite Studio</a><strong>Public graph</strong><a href="/try/player/?app=irc">Chat</a>' +
                  '<a href="/try/player/?app=forums">Forums</a>' +
                  '<a href="/try/graph/">Connections</a>' +
                  '<a href="/try/player/?app=irc&amp;room=links">Link discussions</a></nav>',
                { html: true },
              );
            },
          });
        if (
          !cabinet &&
          room === "player" &&
          url.searchParams.get("app") === "loomdeep" &&
          !hasOverride(url.searchParams)
        )
          rewrite.on("#midway", {
            element(el) {
              el.prepend(
                '<a href="/try/realms/hollow.html">Play Bell Hollow</a><a href="/try/realms/expedition.html">Play Lantern Trail</a><a href="/try/realms/">Play Realms</a>',
                { html: true },
              );
            },
          });
        // Some browsers need an explicit same-origin socket URL in addition
        // to 'self'. Keep peer selections and private Explorer disconnected.
        const wsBase = (url.protocol === "https:" ? "wss://" : "ws://") + url.host;
        const paletteEligible = [
          "store",
          "player",
          "graph",
          "pages",
          "community",
          "realms",
          "reach",
          "haven",
          "sprites",
        ].includes(room);
        if (noOverride && paletteEligible) {
          const extraConnect = [wsBase + privateStreamPath];
          if (room === "player") {
            extraConnect.push(wsBase + pairRelayPath);
            if (["irc", "chat"].includes(url.searchParams.get("app") ?? "")) {
              extraConnect.push(wsBase + chatPath);
            }
          }
          let policy = result.headers.get("content-security-policy");
          if (policy) {
            policy = policy.replace("connect-src 'self'", "connect-src 'self' " + extraConnect.join(" "));
            if (room === "store" && !policy.includes("worker-src")) policy += "; worker-src 'self'";
            policy = appendManifestSrcCsp(policy);
            result.headers.set("content-security-policy", policy);
          }
          rewrite.on("head", {
            element(el) {
              if (cabinet) return;
              el.append('<link rel="stylesheet" href="/try/community/palette.css">', { html: true });
            },
          });
          rewrite.on("body", {
            element(el) {
              if (localOnly || cabinet) return;
              el.append('<script type="module" src="/try/community/palette.mjs"></script>', { html: true });
            },
          });
        }
        const strictLocalRoute = room === "tables" || room === "crew";
        if (noOverride && !cabinet) {
          let hasManifest = false;
          if (!strictLocalRoute) {
            const policy = result.headers.get("content-security-policy");
            const nextPolicy = policy ? appendManifestSrcCsp(policy) : policy;
            if (policy && nextPolicy && nextPolicy !== policy) {
              result.headers.set("content-security-policy", nextPolicy);
            }
          }
          const headerManifestNone = hasManifestNone(result.headers.get("content-security-policy"));
          rewrite.on("link[rel]", {
            element(el) {
              if ((el.getAttribute("rel") ?? "").toLowerCase().split(/\s+/).includes("manifest")) {
                hasManifest = true;
              }
            },
          });
          rewrite.on("head", {
            element(el) {
              el.onEndTag((end) => {
                if (localOnly) return;
                if (!hasManifest && !headerManifestNone && !metaManifestNone) {
                  end.before('<link rel="manifest" href="/try/store/manifest.webmanifest">', { html: true });
                }
                end.before('<link rel="stylesheet" href="/try/community/shell.css">', { html: true });
              });
            },
          });
          rewrite.on("body", {
            element(el) {
              if (localOnly) return;
              el.append('<script type="module" src="/try/community/shell.mjs"></script>', { html: true });
            },
          });
        }
        if (room === "player" && !hasOverride(url.searchParams))
          rewrite.on("body", {
            element(el) {
              el.setAttribute("data-launchpad", "");
              el.setAttribute("data-league", "1");
            },
          });
        if (room === "reach" && !hasOverride(url.searchParams))
          rewrite.on("body", {
            element(el) {
              el.setAttribute("data-league", "1");
            },
          });
        if (room === "live" && !hasOverride(url.searchParams)) {
          const isRace = /^\/try\/live\/races(?:\/|$)/.test(url.pathname);
          rewrite.on("body", {
            element(el) {
              el.setAttribute("data-live-cloud", "");
              if (isRace) el.setAttribute("data-shell-mode", "race");
            },
          });
        }
        if (room === "sprites" && !hasOverride(url.searchParams))
          rewrite.on("body", {
            element(el) {
              el.setAttribute("data-launchpad", "");
            },
          });
        if (room === "haven" && !hasOverride(url.searchParams))
          rewrite.on("body", {
            element(el) {
              el.setAttribute("data-haven-online", "");
            },
          });
        // Dedicated game layouts keep their own controls. Offer a clean
        // discussion link without exposing the current world, ticket or save.
        const discussionHost = new Map([
          ["sprites", "header"],
          ["reach", "#crew .settings"],
          ["tables", "header"],
          ["signal", "header"],
          ["realms", "footer"],
          ["haven", "footer"],
          ["crew", "footer"],
        ]).get(room);
        // Table Workshop has a separate connect-src 'none' policy. Keep its
        // discussion link in a new tab so it never opens a network composer.
        if (room !== "tables" && (discussionHost || room === "store") && !hasOverride(url.searchParams))
          rewrite.on("body", {
            element(el) {
              if (localOnly || cabinet) return;
              el.setAttribute("data-graph-room", room);
              el.append('<script type="module" src="/try/community/dock.mjs"></script>', { html: true });
            },
          });
        if (!cabinet && discussionHost && !hasOverride(url.searchParams)) {
          rewrite.on(discussionHost, {
            element(el) {
              el.append(
                "<a data-discuss-app" +
                  (localOnly ? ' target="_blank" rel="noopener noreferrer"' : "") +
                  ' href="/try/player/?app=irc&amp;room=links&amp;target=id%3Aapp%2F' +
                  room +
                  '">Discuss this app' +
                  (localOnly ? " ↗" : "") +
                  "</a>",
                { html: true },
              );
            },
          });
        }
        if (!["store", "live", "pages", "community"].includes(room) && !discussionHost)
          rewrite.on("body", {
            element(el) {
              if (localOnly || cabinet) return;
              if (room && room !== "player" && /^[a-z0-9_-]+$/.test(room)) el.setAttribute("data-graph-room", room);
              el.append('<script type="module" src="/try/community/panel.mjs"></script>', { html: true });
            },
          });
        if (
          ["/try/store/", "/try/realms/", "/try/haven/", "/try/sprites/"].includes(url.pathname) &&
          validClientId(env.GOOGLE_CLIENT_ID)
        ) {
          if (url.pathname === "/try/store/" && androidPresenters(env.GOOGLE_ANDROID_CLIENT_ID).length) {
            rewrite.on("html", {
              element(el) {
                el.setAttribute("data-android-google", "ready");
              },
            });
          }
          // Only public sign-in pages may load Google, after the user opts in.
          const policy = result.headers.get("content-security-policy")!;
          result.headers.set(
            "content-security-policy",
            policy
              .replace("script-src 'self'", "script-src 'self' https://accounts.google.com/gsi/client")
              .replace("img-src 'self'", "img-src 'self' data:")
              .replace("style-src 'self'", "style-src 'self' https://accounts.google.com/gsi/style")
              .replace("connect-src 'self'", "connect-src 'self' https://accounts.google.com/gsi/")
              .replace(/frame-src '(?:none|self)'/, "frame-src 'self' https://accounts.google.com/gsi/"),
          );
          // The GIS button iframe checks its own Referer against the allowed
          // origins. The script element's referrerPolicy only covers that script.
          // Never expose the listing, room, account query or path to Google.
          result.headers.set("Referrer-Policy", "strict-origin");
          // In the shared HTML the private Explorer's meta policy would
          // override this header for subresources created after parsing.
          rewrite.on('meta[name="referrer"]', {
            element(el) {
              el.remove();
            },
          });
          result.headers.set("Cross-Origin-Opener-Policy", "same-origin-allow-popups");
        }
        return rewrite.transform(result);
      }
      return new Response("Not found", { status: 404 });
    };
    return finish(await inner(), EDGE_CACHEABLE_FAVICON_PATHS.has(url.pathname) ? "BYPASS" : undefined);
  },
  // Top-level queue() has no PublicLaunchpad DO instance, so precompiled WASM modules
  // (liveModule/realmModule/gardenModule) are absent here; WASM replay_audit jobs fall
  // back honestly to verified: false / unverified_wasm_worker_limit unless supplied.
  // Likewise gc target "all" reports saves/runs/packages as skipped without DO state.
  async queue(
    batch: {
      queue?: string;
      messages: Array<{ body: unknown; attempts?: number; ack(): void; retry(opts?: { delaySeconds?: number }): void }>;
    },
    env: Env,
  ): Promise<void> {
    const handlers = createDefaultQueueHandlers(env, {
      notifyActors: notifyPrivateActors,
      verifyRun: verifyServerRun,
      ensureRunsPublic: ensureRunsPublicD1,
      sweepSaves,
      sweepRuns,
      sweepPackages,
    });
    const started = performance.now();
    // Broker timestamps, never message bodies or sender-provided clocks.
    // Queue residence is asynchronous and must not be added to HTTP latency.
    const now = Date.now();
    const wait = observedQueueAge(batch.messages, now);
    try {
      const jobs = [];
      for (const message of batch.messages) {
        if (batch.queue === "id-super-jobs" && isProbe(message.body)) {
          await recordProbe(message, env, observedQueueAge([message], now).queueMeanMs);
        } else {
          jobs.push(message);
        }
      }
      if (jobs.length) await consumeQueueBatch({ messages: jobs }, env, handlers);
    } finally {
      console.info("id.queue.timing/v1", {
        release: /^[a-f0-9]{40}$/i.test(env.VERSION ?? "") ? env.VERSION : null,
        ...wait,
        processingMs: Math.max(0, performance.now() - started),
      });
    }
  },
};
