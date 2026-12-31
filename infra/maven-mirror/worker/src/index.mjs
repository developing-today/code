/**
 * Cloudflare Worker + R2 transparent read-through Maven & Gradle mirror.
 *
 * Supported routes:
 *   /health           -> Public minimal JSON health status
 *   /google/*         -> https://dl.google.com/dl/android/maven2/*        (auth required)
 *   /central/*        -> https://repo.maven.apache.org/maven2/*           (auth required)
 *   /gradle-plugins/* -> https://plugins.gradle.org/m2/*                  (auth required)
 *   /distributions/*  -> https://services.gradle.org/distributions/*      (auth required)
 *
 * Security & reliability posture:
 *   - Fail-closed authentication on all proxy/artifact routes via env.MIRROR_AUTH_TOKEN
 *     (Authorization: Bearer <token> or HTTP Basic password == <token>, constant-time).
 *   - Bounded 8-round fixed-point percent-decode path traversal & query-smuggling guard.
 *   - Manual redirect loop (max 5 hops) validating HTTPS-only allowlisted upstream/CDN hosts.
 *   - Strict artifact size limits (64 MiB Maven, 256 MiB Gradle distributions),
 *     zero-RAM FixedLengthStream streaming for >64 MiB distributions, and integrity-checked
 *     R2 writes so truncated objects are never stored permanently.
 */

export const UPSTREAMS = Object.freeze({
  google: "https://dl.google.com/dl/android/maven2/",
  central: "https://repo.maven.apache.org/maven2/",
  "gradle-plugins": "https://plugins.gradle.org/m2/",
  distributions: "https://services.gradle.org/distributions/",
});

export const UPSTREAM_FALLBACKS = Object.freeze({
  // Official Google Cloud public mirror of Maven Central, used automatically when
  // repo.maven.apache.org returns 403/429/5xx on shared Cloudflare Workers egress.
  central: Object.freeze(["https://maven-central.storage-download.googleapis.com/maven2/"]),
});

export const ALLOWED_UPSTREAM_HOSTS = Object.freeze([
  "dl.google.com",
  "repo.maven.apache.org",
  "repo1.maven.org",
  "maven-central.storage-download.googleapis.com",
  "plugins.gradle.org",
  "plugins-artifacts.gradle.org",
  "services.gradle.org",
  "downloads.gradle.org",
  "downloads.gradle-dn.com",
  "objects.githubusercontent.com",
  "github.com",
  "release-assets.githubusercontent.com",
]);

const ALLOWED_UPSTREAM_HOST_SET = new Set(ALLOWED_UPSTREAM_HOSTS);

export const IMMUTABLE_EXTENSIONS = Object.freeze([
  ".jar",
  ".aar",
  ".pom",
  ".module",
  ".zip",
  ".sha1",
  ".sha256",
  ".sha512",
  ".md5",
]);

export const IMMUTABLE_CACHE_CONTROL = "public, max-age=31536000, immutable";
export const METADATA_TTL_SECONDS = 300;
export const METADATA_CACHE_CONTROL = `public, max-age=${METADATA_TTL_SECONDS}`;
export const DEFAULT_MAX_RETRIES = 3;
export const DEFAULT_BASE_DELAY_MS = 200;
export const DEFAULT_MAX_RETRY_DELAY_MS = 5000;
export const MAX_REDIRECT_HOPS = 5;
export const MAX_MAVEN_BYTES = 64 * 1024 * 1024; // 64 MiB
export const MAX_DISTRIBUTION_BYTES = 256 * 1024 * 1024; // 256 MiB
export const MAX_BUFFERED_CACHE_BYTES = 32 * 1024 * 1024; // 32 MiB chunked buffer cap (<=64 MiB peak copy under 128 MiB Worker limit)
export const MAX_PATH_SEGMENTS = 64;
export const MAX_R2_KEY_BYTES = 512;
export const WWW_AUTHENTICATE_HEADER = 'Bearer realm="id-maven-mirror"';

const TEXT_ENCODER = new TextEncoder();
const CONTROL_OR_WHITESPACE_RE = /[\u0000-\u0020\u007f]/;
const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f]/;
const HTML_CONTENT_TYPE_RE = /(?:text\/html|application\/xhtml\+xml)/i;
const IPV4_LITERAL_RE = /^\d{1,3}(?:\.\d{1,3}){3}$/;
const NUMERIC_OR_HEX_HOST_RE = /^(?:0x[0-9a-f]+|\d+)$/i;
const REDIRECT_STATUSES = new Set([301, 302, 303, 307, 308]);

class UpstreamPolicyError extends Error {
  constructor(message) {
    super(message);
    this.name = "UpstreamPolicyError";
  }
}

/**
 * Determine whether a relative artifact path is mutable Maven metadata
 * (maven-metadata.xml and its companion checksum files).
 */
export function isMetadataPath(relativePath) {
  const slashIdx = relativePath.lastIndexOf("/");
  const base = (slashIdx === -1 ? relativePath : relativePath.slice(slashIdx + 1)).toLowerCase();
  return (
    base === "maven-metadata.xml" ||
    base === "maven-metadata.xml.sha1" ||
    base === "maven-metadata.xml.sha256" ||
    base === "maven-metadata.xml.sha512" ||
    base === "maven-metadata.xml.md5"
  );
}

/**
 * Determine whether a relative artifact path is an immutable artifact eligible
 * for long-term caching in R2.
 */
export function isImmutablePath(relativePath) {
  if (isMetadataPath(relativePath)) {
    return false;
  }
  const lower = relativePath.toLowerCase();
  return IMMUTABLE_EXTENSIONS.some((ext) => lower.endsWith(ext));
}

/**
 * Return the maximum permitted response byte size for a mirror route prefix.
 */
export function getMaxBytesForPrefix(prefix, limits = {}) {
  const maxMaven = limits.maxMavenBytes ?? MAX_MAVEN_BYTES;
  const maxDist = limits.maxDistributionBytes ?? MAX_DISTRIBUTION_BYTES;
  return prefix === "distributions" ? maxDist : maxMaven;
}

/**
 * Constant-time token comparison using Web Crypto SHA-256 digests so
 * both length and content timing side-channels are eliminated.
 */
export async function timingSafeTokenEqual(provided, expected) {
  if (typeof provided !== "string" || typeof expected !== "string" || expected.length === 0) {
    return false;
  }
  const encoder = new TextEncoder();
  const [providedHash, expectedHash] = await Promise.all([
    crypto.subtle.digest("SHA-256", encoder.encode(provided)),
    crypto.subtle.digest("SHA-256", encoder.encode(expected)),
  ]);
  if (typeof crypto.subtle?.timingSafeEqual === "function") {
    return crypto.subtle.timingSafeEqual(providedHash, expectedHash);
  }
  const a = new Uint8Array(providedHash);
  const b = new Uint8Array(expectedHash);
  let diff = 0;
  for (let i = 0; i < a.length; i += 1) {
    diff |= a[i] ^ b[i];
  }
  return diff === 0;
}

/**
 * Extract a candidate mirror token from an Authorization header.
 * Supports:
 *   - Authorization: Bearer <token>
 *   - Authorization: Basic <base64(username:token)>  (Gradle credentials {} compatibility)
 */
export function extractAuthToken(authHeader) {
  if (typeof authHeader !== "string" || authHeader.length === 0) {
    return null;
  }
  const trimmed = authHeader.trim();
  const bearerMatch = /^Bearer\s+(\S+)$/i.exec(trimmed);
  if (bearerMatch) {
    return bearerMatch[1];
  }

  const basicMatch = /^Basic\s+([A-Za-z0-9+/=]+)$/i.exec(trimmed);
  if (basicMatch) {
    let decoded;
    try {
      const binary = atob(basicMatch[1]);
      const bytes = new Uint8Array(binary.length);
      for (let i = 0; i < binary.length; i += 1) {
        bytes[i] = binary.charCodeAt(i);
      }
      decoded = new TextDecoder().decode(bytes);
    } catch {
      return null;
    }
    const colonIdx = decoded.indexOf(":");
    if (colonIdx === -1) {
      return null;
    }
    const password = decoded.slice(colonIdx + 1);
    return password.length > 0 ? password : null;
  }

  return null;
}

/**
 * Authenticate a proxy/artifact request against env.MIRROR_AUTH_TOKEN.
 * Fails closed with 503 when MIRROR_AUTH_TOKEN is unset unless
 * env.ALLOW_UNAUTHENTICATED_TESTS === "1" is explicitly set for local tests.
 */
export async function authenticateRequest(request, env) {
  const configuredToken =
    typeof env?.MIRROR_AUTH_TOKEN === "string" ? env.MIRROR_AUTH_TOKEN.trim() : "";

  if (!configuredToken) {
    if (env?.ALLOW_UNAUTHENTICATED_TESTS === "1") {
      return { ok: true, mode: "test-bypass" };
    }
    return {
      ok: false,
      status: 503,
      error: "Mirror authentication is not configured",
      headers: {},
    };
  }

  const candidate = extractAuthToken(request.headers.get("Authorization"));
  if (!candidate) {
    return {
      ok: false,
      status: 401,
      error: "Authentication required",
      headers: { "WWW-Authenticate": WWW_AUTHENTICATE_HEADER },
    };
  }

  const matched = await timingSafeTokenEqual(candidate, configuredToken);
  if (!matched) {
    return {
      ok: false,
      status: 401,
      error: "Invalid authentication credentials",
      headers: { "WWW-Authenticate": WWW_AUTHENTICATE_HEADER },
    };
  }

  return { ok: true, mode: "authenticated" };
}

/**
 * Return true if hostname is an IP literal, loopback, link-local, or private host.
 */
export function isPrivateOrIpHost(hostname) {
  if (typeof hostname !== "string" || hostname.length === 0) {
    return true;
  }
  const normalized = hostname.toLowerCase().replace(/\.$/, "");
  if (
    normalized === "localhost" ||
    normalized.endsWith(".localhost") ||
    normalized.endsWith(".local") ||
    normalized.endsWith(".internal") ||
    normalized.startsWith("[") ||
    normalized.includes(":") ||
    IPV4_LITERAL_RE.test(normalized) ||
    NUMERIC_OR_HEX_HOST_RE.test(normalized)
  ) {
    return true;
  }
  return false;
}

/**
 * Validate an upstream or redirect Location URL against HTTPS-only and
 * the explicit Maven/Gradle upstream & CDN host allowlist.
 */
export function validateUpstreamRedirectUrl(rawLocation, baseUrl) {
  if (typeof rawLocation !== "string" || rawLocation.trim() === "" || CONTROL_CHAR_RE.test(rawLocation)) {
    return { ok: false, error: "Invalid upstream redirect location" };
  }

  let target;
  try {
    target = baseUrl ? new URL(rawLocation, baseUrl) : new URL(rawLocation);
  } catch {
    return { ok: false, error: "Malformed upstream redirect URL" };
  }

  if (target.protocol !== "https:") {
    return { ok: false, error: `Disallowed upstream redirect protocol: ${target.protocol}` };
  }

  if (target.username !== "" || target.password !== "") {
    return { ok: false, error: "Credentials in upstream redirect URL are not allowed" };
  }

  if (target.port !== "" && target.port !== "443") {
    return { ok: false, error: `Disallowed upstream redirect port: ${target.port}` };
  }

  const host = target.hostname.toLowerCase().replace(/\.$/, "");
  if (isPrivateOrIpHost(host)) {
    return { ok: false, error: `Disallowed private or IP upstream host: ${host}` };
  }

  if (!ALLOWED_UPSTREAM_HOST_SET.has(host)) {
    return { ok: false, error: `Disallowed upstream redirect host: ${host}` };
  }

  return { ok: true, url: target.toString(), host };
}

/**
 * Strictly validate and decode a request URL into an upstream target.
 * Rejects query smuggling, path traversal (including encoded/double-encoded),
 * backslashes, empty segments, control characters, and unknown prefixes.
 */
export function parseMirrorRequest(requestUrl) {
  let rawPathFromInput = null;
  if (typeof requestUrl === "string") {
    const schemeEnd = requestUrl.indexOf("://");
    if (schemeEnd !== -1) {
      const authorityStart = schemeEnd + 3;
      const slashIdx = requestUrl.indexOf("/", authorityStart);
      const queryIdx = requestUrl.indexOf("?", authorityStart);
      const hashIdx = requestUrl.indexOf("#", authorityStart);
      let authorityEnd = requestUrl.length;
      if (slashIdx !== -1) authorityEnd = Math.min(authorityEnd, slashIdx);
      if (queryIdx !== -1) authorityEnd = Math.min(authorityEnd, queryIdx);
      if (hashIdx !== -1) authorityEnd = Math.min(authorityEnd, hashIdx);

      if (slashIdx !== -1 && slashIdx === authorityEnd) {
        let pathEnd = requestUrl.length;
        if (queryIdx !== -1 && queryIdx > slashIdx) pathEnd = Math.min(pathEnd, queryIdx);
        if (hashIdx !== -1 && hashIdx > slashIdx) pathEnd = Math.min(pathEnd, hashIdx);
        rawPathFromInput = requestUrl.slice(slashIdx, pathEnd);
      } else {
        rawPathFromInput = "/";
      }
    }
  }

  let url;
  try {
    url = requestUrl instanceof URL ? requestUrl : new URL(requestUrl);
  } catch {
    return { ok: false, status: 400, error: "Invalid request URL" };
  }

  // Reject any query string or fragment to prevent cache poisoning / query smuggling.
  if (url.search !== "") {
    return { ok: false, status: 400, error: "Query strings are not allowed" };
  }
  if (url.hash !== "" || (typeof requestUrl === "string" && requestUrl.includes("#"))) {
    return { ok: false, status: 400, error: "URL fragments are not allowed" };
  }

  const rawPath = rawPathFromInput ?? url.pathname;

  if (rawPath === "/health") {
    return { ok: true, kind: "health" };
  }

  if (rawPath.includes("\\") || CONTROL_OR_WHITESPACE_RE.test(rawPath)) {
    return { ok: false, status: 400, error: "Invalid characters in path" };
  }

  // Bounded fixed-point percent-decode to stop multi-layer encoded traversal.
  const MAX_PERCENT_DECODE_ROUNDS = 8;
  const baseSegmentCount = rawPath.split("/").length;
  if (baseSegmentCount - 1 > MAX_PATH_SEGMENTS) {
    return { ok: false, status: 400, error: "Artifact path exceeds maximum segment count" };
  }
  const checkCandidatePath = (candidate) => {
    if (candidate.includes("\\") || candidate.includes("\0") || CONTROL_OR_WHITESPACE_RE.test(candidate)) {
      return { ok: false, status: 400, error: "Invalid characters in decoded path" };
    }
    if (candidate.includes(":")) {
      return { ok: false, status: 400, error: "Colons are not allowed in artifact path" };
    }
    if (candidate.includes("//")) {
      return { ok: false, status: 400, error: "Empty path segments are not allowed" };
    }
    const parts = candidate.split("/");
    if (parts.length !== baseSegmentCount) {
      return { ok: false, status: 400, error: "Encoded path separators are not allowed" };
    }
    const rawSegs = parts.slice(1);
    if (rawSegs.some((seg) => seg === "." || seg === "..")) {
      return { ok: false, status: 400, error: "Path traversal is not allowed" };
    }
    return null;
  };

  let currentDecoded = rawPath;
  const initialErr = checkCandidatePath(currentDecoded);
  if (initialErr) {
    return initialErr;
  }

  let converged = false;
  for (let round = 0; round < MAX_PERCENT_DECODE_ROUNDS; round += 1) {
    let nextDecoded;
    try {
      nextDecoded = decodeURIComponent(currentDecoded);
    } catch {
      return { ok: false, status: 400, error: "Malformed percent-encoding in path" };
    }
    const roundErr = checkCandidatePath(nextDecoded);
    if (roundErr) {
      return roundErr;
    }
    if (nextDecoded === currentDecoded) {
      converged = true;
      break;
    }
    currentDecoded = nextDecoded;
  }
  if (!converged) {
    return { ok: false, status: 400, error: "Excessive percent-encoding in path" };
  }

  if (!rawPath.startsWith("/")) {
    return { ok: false, status: 400, error: "Path must start with /" };
  }

  const slashAfterPrefix = rawPath.indexOf("/", 1);
  if (slashAfterPrefix === -1) {
    return { ok: false, status: 404, error: "Unknown mirror prefix" };
  }

  const prefix = rawPath.slice(1, slashAfterPrefix);
  const upstreamBase = Object.hasOwn(UPSTREAMS, prefix) ? UPSTREAMS[prefix] : undefined;
  if (!upstreamBase) {
    return { ok: false, status: 404, error: `Unknown mirror prefix: ${prefix}` };
  }

  const relativePath = rawPath.slice(slashAfterPrefix + 1);
  if (!relativePath || relativePath.endsWith("/")) {
    return { ok: false, status: 400, error: "Artifact path must reference a file" };
  }

  const normalizedSegments = relativePath.split("/");
  if (normalizedSegments.length + 1 > MAX_PATH_SEGMENTS) {
    return { ok: false, status: 400, error: "Artifact path exceeds maximum segment count" };
  }
  if (normalizedSegments.some((seg) => seg === "" || seg === "." || seg === "..")) {
    return { ok: false, status: 400, error: "Invalid artifact path segments" };
  }

  const r2Key = `${prefix}/${relativePath}`;
  if (TEXT_ENCODER.encode(r2Key).byteLength > MAX_R2_KEY_BYTES) {
    return { ok: false, status: 400, error: "Artifact path exceeds maximum R2 key length" };
  }

  // Final defense-in-depth: verify resolved upstream URL remains under upstreamBase.
  const upstreamUrl = new URL(relativePath, upstreamBase).toString();
  if (!upstreamUrl.startsWith(upstreamBase)) {
    return { ok: false, status: 400, error: "Resolved upstream URL escapes allowlist" };
  }

  const fallbackBases = Object.hasOwn(UPSTREAM_FALLBACKS, prefix) ? UPSTREAM_FALLBACKS[prefix] : [];
  const upstreamFallbackUrls = [];
  for (const fbBase of fallbackBases) {
    const fbUrl = new URL(relativePath, fbBase).toString();
    if (fbUrl.startsWith(fbBase)) {
      upstreamFallbackUrls.push(fbUrl);
    }
  }

  const decodedSlashAfterPrefix = currentDecoded.indexOf("/", 1);
  const decodedRelativePath =
    decodedSlashAfterPrefix === -1 ? relativePath : currentDecoded.slice(decodedSlashAfterPrefix + 1);
  const metadata = isMetadataPath(decodedRelativePath);
  const immutable = isImmutablePath(decodedRelativePath);

  return {
    ok: true,
    kind: "artifact",
    prefix,
    relativePath,
    r2Key,
    upstreamUrl,
    upstreamFallbackUrls,
    isMetadata: metadata,
    isImmutable: immutable,
    cacheable: metadata || immutable,
  };
}

function isRetryableStatus(status) {
  return status === 429 || (status >= 500 && status <= 599);
}

function parseRetryAfterMs(headerValue, maxDelayMs) {
  if (!headerValue) {
    return null;
  }
  const seconds = Number(headerValue.trim());
  if (Number.isFinite(seconds) && seconds >= 0) {
    return Math.min(Math.round(seconds * 1000), maxDelayMs);
  }
  const dateMs = Date.parse(headerValue);
  if (Number.isFinite(dateMs)) {
    const delta = Math.max(0, dateMs - Date.now());
    return Math.min(delta, maxDelayMs);
  }
  return null;
}

function parseContentLength(headerValue) {
  if (headerValue === null || headerValue === undefined) {
    return { present: false, valid: true, value: null };
  }
  const trimmed = String(headerValue).trim();
  if (!/^\d+$/.test(trimmed)) {
    return { present: true, valid: false, value: null };
  }
  const value = Number(trimmed);
  if (!Number.isSafeInteger(value) || value < 0) {
    return { present: true, valid: false, value: null };
  }
  return { present: true, valid: true, value };
}

function isHtmlContentType(contentType) {
  return typeof contentType === "string" && HTML_CONTENT_TYPE_RE.test(contentType);
}

function defaultSleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function cancelBodySafely(body) {
  if (!body) return;
  try {
    await body.cancel();
  } catch {
    // ignore cancel errors
  }
}

function errorResponse(status, message, extraHeaders = {}, method = "GET") {
  const payload = JSON.stringify({ error: message });
  return new Response(method === "HEAD" ? null : payload, {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
      "X-Mirror-Cache": "ERROR",
      ...extraHeaders,
    },
  });
}

function buildArtifactHeaders(sourceHeaders, { cacheStatus, prefix, isImmutable, isMetadata, status }) {
  const headers = new Headers();
  const contentType = sourceHeaders.get("Content-Type");
  if (contentType) headers.set("Content-Type", contentType);
  const contentLength = sourceHeaders.get("Content-Length");
  if (contentLength) headers.set("Content-Length", contentLength);
  const etag = sourceHeaders.get("ETag");
  if (etag) headers.set("ETag", etag);
  const lastModified = sourceHeaders.get("Last-Modified");
  if (lastModified) headers.set("Last-Modified", lastModified);

  headers.set("X-Mirror-Cache", cacheStatus);
  headers.set("X-Mirror-Upstream", prefix);

  if (status === 200 && cacheStatus !== "BYPASS" && isImmutable && !isHtmlContentType(contentType)) {
    headers.set("Cache-Control", IMMUTABLE_CACHE_CONTROL);
  } else if (status === 200 && cacheStatus !== "BYPASS" && isMetadata && !isHtmlContentType(contentType)) {
    headers.set("Cache-Control", METADATA_CACHE_CONTROL);
  } else {
    headers.set("Cache-Control", "no-store");
  }

  return headers;
}

function isFreshMetadata(object, nowMs) {
  const cachedAtRaw = object?.customMetadata?.cachedAt;
  if (cachedAtRaw) {
    const cachedAt = Number(cachedAtRaw);
    if (Number.isFinite(cachedAt)) {
      return nowMs - cachedAt < METADATA_TTL_SECONDS * 1000;
    }
  }
  if (object?.uploaded instanceof Date) {
    return nowMs - object.uploaded.getTime() < METADATA_TTL_SECONDS * 1000;
  }
  return false;
}

async function fetchSingleHopWithRetry(url, method, options) {
  const {
    fetchImpl,
    sleepImpl,
    maxRetries,
    baseDelayMs,
    maxRetryDelayMs,
  } = options;

  let lastResponse = null;
  let lastError = null;

  for (let attempt = 0; attempt <= maxRetries; attempt += 1) {
    try {
      const response = await fetchImpl(url, {
        method,
        headers: {
          "User-Agent": "id-maven-mirror/1.0 (+https://github.com/developing-today/code)",
        },
        redirect: "manual",
      });

      if (!isRetryableStatus(response.status) || attempt === maxRetries) {
        return response;
      }

      lastResponse = response;
      await cancelBodySafely(response.body);

      const retryAfterMs = parseRetryAfterMs(response.headers.get("Retry-After"), maxRetryDelayMs);
      const backoffMs = Math.min(baseDelayMs * Math.pow(2, attempt), maxRetryDelayMs);
      await sleepImpl(retryAfterMs !== null ? retryAfterMs : backoffMs);
    } catch (err) {
      lastError = err;
      if (attempt === maxRetries) {
        throw err;
      }
      const backoffMs = Math.min(baseDelayMs * Math.pow(2, attempt), maxRetryDelayMs);
      await sleepImpl(backoffMs);
    }
  }

  if (lastResponse) {
    return lastResponse;
  }
  throw lastError ?? new Error("Upstream fetch failed");
}

/**
 * Fetch an upstream URL with bounded manual redirect validation (HTTPS + host allowlist)
 * and exponential-backoff retry on transient 429/5xx/network errors.
 */
async function fetchUpstreamWithSafeRedirects(initialUrl, method, options) {
  const maxRedirectHops = options.maxRedirectHops ?? MAX_REDIRECT_HOPS;
  const initialCheck = validateUpstreamRedirectUrl(initialUrl);
  if (!initialCheck.ok) {
    throw new UpstreamPolicyError(initialCheck.error);
  }

  let currentUrl = initialCheck.url;
  for (let hop = 0; hop <= maxRedirectHops; hop += 1) {
    const response = await fetchSingleHopWithRetry(currentUrl, method, options);
    if (!REDIRECT_STATUSES.has(response.status)) {
      return response;
    }

    await cancelBodySafely(response.body);

    if (hop === maxRedirectHops) {
      throw new UpstreamPolicyError(`Upstream exceeded maximum redirects (${maxRedirectHops})`);
    }

    const location = response.headers.get("Location");
    if (!location) {
      throw new UpstreamPolicyError("Upstream redirect missing Location header");
    }

    const validated = validateUpstreamRedirectUrl(location, currentUrl);
    if (!validated.ok) {
      throw new UpstreamPolicyError(validated.error);
    }

    currentUrl = validated.url;
  }

  throw new UpstreamPolicyError(`Upstream exceeded maximum redirects (${maxRedirectHops})`);
}

function buildR2PutOptions(upstreamResponse, parsed, nowMs) {
  const contentType = upstreamResponse.headers.get("Content-Type") || "application/octet-stream";
  const httpMetadata = {
    contentType,
    cacheControl: parsed.isImmutable ? IMMUTABLE_CACHE_CONTROL : METADATA_CACHE_CONTROL,
  };
  const customMetadata = {
    upstream: parsed.prefix,
    cachedAt: String(nowMs),
    kind: parsed.isImmutable ? "immutable" : "metadata",
  };
  const etag = upstreamResponse.headers.get("ETag");
  if (etag) customMetadata.upstreamEtag = etag;
  return { httpMetadata, customMetadata };
}

function concatChunks(chunks, total) {
  const out = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return out.buffer;
}

async function readStreamWithLimit(stream, maxBytes) {
  const reader = stream.getReader();
  const chunks = [];
  let total = 0;

  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    const chunk = value instanceof Uint8Array ? value : new Uint8Array(value);
    total += chunk.byteLength;
    if (total > maxBytes) {
      try {
        await reader.cancel();
      } catch {
        // ignore
      }
      return null;
    }
    chunks.push(chunk);
  }

  return concatChunks(chunks, total);
}

/**
 * Pass through a ReadableStream while enforcing a hard upper byte ceiling
 * so runaway chunked upstreams cannot stream unbounded data.
 */
function createBoundedPassThroughStream(sourceStream, maxBytes) {
  let seen = 0;
  const limiter = new TransformStream({
    transform(chunk, controller) {
      const bytes = chunk instanceof Uint8Array ? chunk : new Uint8Array(chunk);
      seen += bytes.byteLength;
      if (seen > maxBytes) {
        controller.error(new Error(`Upstream response exceeded maximum allowed size (${maxBytes} bytes)`));
        return;
      }
      controller.enqueue(bytes);
    },
  });
  sourceStream.pipeTo(limiter.writable).catch(() => {
    // Error is propagated to limiter.readable consumer; avoid unhandled rejection.
  });
  return limiter.readable;
}

/**
 * Stream a known-length body directly to R2 via FixedLengthStream so
 * memory remains constant and byte-count mismatches abort the R2 write.
 */
async function putFixedLengthInR2(bucket, r2Key, stream, expectedLength, putOptions, FixedLengthStreamCtor) {
  const fixed = new FixedLengthStreamCtor(expectedLength);
  const results = await Promise.allSettled([
    bucket.put(r2Key, fixed.readable, putOptions),
    stream.pipeTo(fixed.writable),
  ]);
  for (const res of results) {
    if (res.status === "rejected") {
      throw res.reason;
    }
  }
}

async function storeInR2(bucket, r2Key, stream, upstreamResponse, parsed, nowMs, options) {
  const { maxBufferedCacheBytes, FixedLengthStreamCtor, knownContentLength } = options;
  const putOptions = buildR2PutOptions(upstreamResponse, parsed, nowMs);

  // Known Content-Length: prefer FixedLengthStream (constant RAM + exact length check).
  if (knownContentLength !== null) {
    if (typeof FixedLengthStreamCtor === "function") {
      await putFixedLengthInR2(bucket, r2Key, stream, knownContentLength, putOptions, FixedLengthStreamCtor);
      return true;
    }

    if (knownContentLength > maxBufferedCacheBytes) {
      await cancelBodySafely(stream);
      return false;
    }

    const buffer = await readStreamWithLimit(stream, Math.min(knownContentLength, maxBufferedCacheBytes));
    if (buffer === null) {
      throw new Error(
        `Upstream byte-count mismatch for ${r2Key}: expected ${knownContentLength}, stream exceeded limit`,
      );
    }
    if (buffer.byteLength !== knownContentLength) {
      throw new Error(
        `Upstream byte-count mismatch for ${r2Key}: expected ${knownContentLength}, received ${buffer.byteLength}`,
      );
    }
    await bucket.put(r2Key, buffer, putOptions);
    return true;
  }

  // Unknown-length (chunked): cap buffered caching at maxBufferedCacheBytes.
  // If larger than cap, readStreamWithLimit cancels and returns null so we never
  // OOM and never write a truncated object to R2.
  const buffer = await readStreamWithLimit(stream, maxBufferedCacheBytes);
  if (buffer === null) {
    return false;
  }
  await bucket.put(r2Key, buffer, putOptions);
  return true;
}

/**
 * Create a testable request handler with injectable fetch/sleep/clock/limit options.
 */
export function createMirrorHandler(defaults = {}) {
  const fetchImpl = defaults.fetchImpl ?? ((...args) => globalThis.fetch(...args));
  const sleepImpl = defaults.sleepImpl ?? defaultSleep;
  const nowImpl = defaults.nowImpl ?? (() => Date.now());
  const maxRetries = defaults.maxRetries ?? DEFAULT_MAX_RETRIES;
  const baseDelayMs = defaults.baseDelayMs ?? DEFAULT_BASE_DELAY_MS;
  const maxRetryDelayMs = defaults.maxRetryDelayMs ?? DEFAULT_MAX_RETRY_DELAY_MS;
  const maxRedirectHops = defaults.maxRedirectHops ?? MAX_REDIRECT_HOPS;
  const maxMavenBytes = defaults.maxMavenBytes ?? MAX_MAVEN_BYTES;
  const maxDistributionBytes = defaults.maxDistributionBytes ?? MAX_DISTRIBUTION_BYTES;
  const maxBufferedCacheBytes = defaults.maxBufferedCacheBytes ?? MAX_BUFFERED_CACHE_BYTES;
  const resolveFixedLengthStream = () =>
    "FixedLengthStream" in defaults ? defaults.FixedLengthStream : globalThis.FixedLengthStream;

  return async function handleRequest(request, env, ctx) {
    try {
      const method = request.method.toUpperCase();
      if (method !== "GET" && method !== "HEAD") {
        return errorResponse(405, "Method not allowed", { Allow: "GET, HEAD" }, method);
      }

      const parsed = parseMirrorRequest(request.url);
      if (parsed.ok && parsed.kind === "health") {
        const payload = JSON.stringify({
          ok: true,
          service: "id-maven-mirror",
        });
        return new Response(method === "HEAD" ? null : payload, {
          status: 200,
          headers: {
            "Content-Type": "application/json; charset=utf-8",
            "Cache-Control": "no-store",
          },
        });
      }

      // Enforce authentication on all non-health routes before path routing or upstream fetches.
      const auth = await authenticateRequest(request, env);
      if (!auth.ok) {
        return errorResponse(auth.status, auth.error, auth.headers, method);
      }

      if (!parsed.ok) {
        return errorResponse(parsed.status, parsed.error, {}, method);
      }

      const bucket = env?.MAVEN_CACHE;
      const nowMs = nowImpl();
      const maxAllowedBytes = getMaxBytesForPrefix(parsed.prefix, {
        maxMavenBytes,
        maxDistributionBytes,
      });

      // 1. Check R2 cache first for cacheable artifacts.
      if (bucket && parsed.cacheable) {
        if (method === "HEAD") {
          const meta = await bucket.head(parsed.r2Key);
          if (meta && (parsed.isImmutable || isFreshMetadata(meta, nowMs))) {
            const headers = new Headers();
            if (meta.httpMetadata?.contentType) {
              headers.set("Content-Type", meta.httpMetadata.contentType);
            }
            if (typeof meta.size === "number") {
              headers.set("Content-Length", String(meta.size));
            }
            if (meta.httpEtag) {
              headers.set("ETag", meta.httpEtag);
            }
            headers.set("X-Mirror-Cache", "HIT");
            headers.set("X-Mirror-Upstream", parsed.prefix);
            headers.set(
              "Cache-Control",
              parsed.isImmutable ? IMMUTABLE_CACHE_CONTROL : METADATA_CACHE_CONTROL,
            );
            return new Response(null, { status: 200, headers });
          }
        } else {
          const object = await bucket.get(parsed.r2Key);
          if (object && (parsed.isImmutable || isFreshMetadata(object, nowMs))) {
            const headers = new Headers();
            if (object.httpMetadata?.contentType) {
              headers.set("Content-Type", object.httpMetadata.contentType);
            }
            if (typeof object.size === "number") {
              headers.set("Content-Length", String(object.size));
            }
            if (object.httpEtag) {
              headers.set("ETag", object.httpEtag);
            }
            headers.set("X-Mirror-Cache", "HIT");
            headers.set("X-Mirror-Upstream", parsed.prefix);
            headers.set(
              "Cache-Control",
              parsed.isImmutable ? IMMUTABLE_CACHE_CONTROL : METADATA_CACHE_CONTROL,
            );
            return new Response(object.body, { status: 200, headers });
          }
        }
      }

      // 2. Cache miss (or non-cacheable path): fetch from upstream with safe redirects, retries,
      // and optional official mirror fallback when primary blocks/rate-limits shared Workers egress.
      const candidateUrls = [parsed.upstreamUrl, ...(parsed.upstreamFallbackUrls ?? [])];
      let upstreamResponse = null;
      let lastFetchError = null;
      const fetchOpts = {
        fetchImpl,
        sleepImpl,
        maxRetries,
        baseDelayMs,
        maxRetryDelayMs,
        maxRedirectHops,
      };
      for (let i = 0; i < candidateUrls.length; i += 1) {
        const candidateUrl = candidateUrls[i];
        const hasFallback = i + 1 < candidateUrls.length;
        try {
          const resp = await fetchUpstreamWithSafeRedirects(candidateUrl, method, fetchOpts);
          const shouldFallback =
            hasFallback &&
            (resp.status === 403 || resp.status === 429 || (resp.status >= 500 && resp.status <= 599));
          if (shouldFallback) {
            await cancelBodySafely(resp.body);
            upstreamResponse = resp;
            continue;
          }
          upstreamResponse = resp;
          lastFetchError = null;
          break;
        } catch (err) {
          if (err instanceof UpstreamPolicyError) {
            return errorResponse(502, err.message, { "X-Mirror-Upstream": parsed.prefix }, method);
          }
          lastFetchError = err;
          if (!hasFallback) {
            break;
          }
        }
      }
      if (!upstreamResponse) {
        return errorResponse(
          502,
          `Upstream fetch failed: ${lastFetchError?.message || String(lastFetchError)}`,
          { "X-Mirror-Upstream": parsed.prefix },
          method,
        );
      }

      // 3. Enforce strict size ceiling on Content-Length before streaming or caching.
      const cl = parseContentLength(upstreamResponse.headers.get("Content-Length"));
      if (cl.present && !cl.valid) {
        await cancelBodySafely(upstreamResponse.body);
        return errorResponse(
          502,
          "Upstream returned invalid Content-Length",
          { "X-Mirror-Upstream": parsed.prefix },
          method,
        );
      }
      if (cl.present && cl.value > maxAllowedBytes) {
        await cancelBodySafely(upstreamResponse.body);
        return errorResponse(
          502,
          `Upstream response exceeds maximum allowed size (${maxAllowedBytes} bytes)`,
          { "X-Mirror-Upstream": parsed.prefix },
          method,
        );
      }

      const upstreamContentType = upstreamResponse.headers.get("Content-Type");
      const knownContentLength = cl.present ? cl.value : null;
      const effectiveClientLimit =
        knownContentLength !== null ? Math.min(knownContentLength, maxAllowedBytes) : maxAllowedBytes;
      const shouldCache =
        method === "GET" &&
        Boolean(bucket) &&
        parsed.cacheable &&
        upstreamResponse.status === 200 &&
        !isHtmlContentType(upstreamContentType) &&
        upstreamResponse.body !== null;

      const FixedLengthStreamCtor = resolveFixedLengthStream();

      if (shouldCache) {
        // Large known-length artifacts (>maxBufferedCacheBytes, e.g., 135 MB Gradle distributions):
        // Avoid tee() buffering in isolate RAM by streaming directly into R2 via
        // FixedLengthStream (which aborts on truncation) and serving from R2.
        if (knownContentLength !== null && knownContentLength > maxBufferedCacheBytes) {
          if (typeof FixedLengthStreamCtor === "function") {
            const putOptions = buildR2PutOptions(upstreamResponse, parsed, nowMs);
            try {
              await putFixedLengthInR2(
                bucket,
                parsed.r2Key,
                upstreamResponse.body,
                knownContentLength,
                putOptions,
                FixedLengthStreamCtor,
              );
            } catch (err) {
              console.error(
                JSON.stringify({
                  event: "r2_large_stream_put_failed",
                  r2Key: parsed.r2Key,
                  expectedBytes: knownContentLength,
                  error: err?.message || String(err),
                }),
              );
              return errorResponse(
                502,
                "Upstream stream failed integrity verification while caching large artifact",
                { "X-Mirror-Upstream": parsed.prefix },
                method,
              );
            }

            const stored = await bucket.get(parsed.r2Key);
            if (!stored) {
              return errorResponse(
                502,
                "Cached artifact unavailable immediately after R2 write",
                { "X-Mirror-Upstream": parsed.prefix },
                method,
              );
            }
            const responseHeaders = buildArtifactHeaders(upstreamResponse.headers, {
              cacheStatus: "MISS",
              prefix: parsed.prefix,
              isImmutable: parsed.isImmutable,
              isMetadata: parsed.isMetadata,
              status: 200,
            });
            return new Response(stored.body, { status: 200, headers: responseHeaders });
          }

          // FixedLengthStream unavailable: pass-through safely without buffering in RAM.
          const bypassHeaders = buildArtifactHeaders(upstreamResponse.headers, {
            cacheStatus: "BYPASS",
            prefix: parsed.prefix,
            isImmutable: parsed.isImmutable,
            isMetadata: parsed.isMetadata,
            status: upstreamResponse.status,
          });
          return new Response(createBoundedPassThroughStream(upstreamResponse.body, effectiveClientLimit), {
            status: upstreamResponse.status,
            headers: bypassHeaders,
          });
        }

        const chunkCacheCap = Math.min(maxBufferedCacheBytes, maxAllowedBytes);

        // Standard streaming cache fill when ExecutionContext.waitUntil is available.
        if (ctx && typeof ctx.waitUntil === "function") {
          const responseHeaders = buildArtifactHeaders(upstreamResponse.headers, {
            cacheStatus: "MISS",
            prefix: parsed.prefix,
            isImmutable: parsed.isImmutable,
            isMetadata: parsed.isMetadata,
            status: upstreamResponse.status,
          });
          const [rawClientStream, cacheStream] = upstreamResponse.body.tee();
          const clientStream = createBoundedPassThroughStream(rawClientStream, effectiveClientLimit);
          const putPromise = storeInR2(bucket, parsed.r2Key, cacheStream, upstreamResponse, parsed, nowMs, {
            maxBufferedCacheBytes: chunkCacheCap,
            FixedLengthStreamCtor,
            knownContentLength,
          }).catch((err) => {
            console.error(
              JSON.stringify({
                event: "r2_cache_put_failed",
                r2Key: parsed.r2Key,
                error: err?.message || String(err),
              }),
            );
          });
          ctx.waitUntil(putPromise);
          return new Response(clientStream, {
            status: upstreamResponse.status,
            headers: responseHeaders,
          });
        }

        // Synchronous fallback when ctx.waitUntil is absent (e.g., direct handler invocation).
        if (knownContentLength === null) {
          // Read up to chunkCacheCap incrementally; if larger, pass through without OOM or R2 write.
          const reader = upstreamResponse.body.getReader();
          const chunks = [];
          let total = 0;
          let exceeded = false;

          while (true) {
            const { done, value } = await reader.read();
            if (done) break;
            const chunk = value instanceof Uint8Array ? value : new Uint8Array(value);
            total += chunk.byteLength;
            chunks.push(chunk);
            if (total > chunkCacheCap) {
              exceeded = true;
              break;
            }
          }

          if (!exceeded) {
            const completeBuffer = concatChunks(chunks, total);
            const putOptions = buildR2PutOptions(upstreamResponse, parsed, nowMs);
            try {
              await bucket.put(parsed.r2Key, completeBuffer, putOptions);
            } catch (err) {
              console.error(
                JSON.stringify({
                  event: "r2_cache_put_failed",
                  r2Key: parsed.r2Key,
                  error: err?.message || String(err),
                }),
              );
            }
            const responseHeaders = buildArtifactHeaders(upstreamResponse.headers, {
              cacheStatus: "MISS",
              prefix: parsed.prefix,
              isImmutable: parsed.isImmutable,
              isMetadata: parsed.isMetadata,
              status: upstreamResponse.status,
            });
            return new Response(completeBuffer, {
              status: upstreamResponse.status,
              headers: responseHeaders,
            });
          }

          // Exceeded cache cap: stitch buffered prefix + remaining reader into bounded pass-through.
          let prefixIdx = 0;
          let emitted = 0;
          const passThrough = new ReadableStream({
            async pull(controller) {
              if (prefixIdx < chunks.length) {
                const next = chunks[prefixIdx];
                chunks[prefixIdx] = null;
                prefixIdx += 1;
                emitted += next.byteLength;
                if (emitted > maxAllowedBytes) {
                  await reader.cancel().catch(() => {});
                  controller.error(
                    new Error(`Upstream response exceeded maximum allowed size (${maxAllowedBytes} bytes)`),
                  );
                  return;
                }
                controller.enqueue(next);
                return;
              }
              const { done, value } = await reader.read();
              if (done) {
                controller.close();
                return;
              }
              const next = value instanceof Uint8Array ? value : new Uint8Array(value);
              emitted += next.byteLength;
              if (emitted > maxAllowedBytes) {
                await reader.cancel().catch(() => {});
                controller.error(
                  new Error(`Upstream response exceeded maximum allowed size (${maxAllowedBytes} bytes)`),
                );
                return;
              }
              controller.enqueue(next);
            },
            async cancel() {
              await reader.cancel().catch(() => {});
            },
          });
          const bypassHeaders = buildArtifactHeaders(upstreamResponse.headers, {
            cacheStatus: "BYPASS",
            prefix: parsed.prefix,
            isImmutable: parsed.isImmutable,
            isMetadata: parsed.isMetadata,
            status: upstreamResponse.status,
          });
          return new Response(passThrough, {
            status: upstreamResponse.status,
            headers: bypassHeaders,
          });
        }

        const effectiveLimit = Math.min(knownContentLength, maxAllowedBytes, chunkCacheCap);
        let clientBytes;
        try {
          clientBytes = await readStreamWithLimit(upstreamResponse.body, effectiveLimit);
        } catch (err) {
          console.error(
            JSON.stringify({
              event: "upstream_stream_read_failed",
              r2Key: parsed.r2Key,
              error: err?.message || String(err),
            }),
          );
          return errorResponse(
            502,
            "Upstream stream failed while reading response body",
            { "X-Mirror-Upstream": parsed.prefix },
            method,
          );
        }
        if (clientBytes === null || clientBytes.byteLength !== knownContentLength) {
          return errorResponse(
            502,
            "Upstream response body length did not match Content-Length",
            { "X-Mirror-Upstream": parsed.prefix },
            method,
          );
        }

        const putOptions = buildR2PutOptions(upstreamResponse, parsed, nowMs);
        try {
          await bucket.put(parsed.r2Key, clientBytes, putOptions);
        } catch (err) {
          console.error(
            JSON.stringify({
              event: "r2_cache_put_failed",
              r2Key: parsed.r2Key,
              error: err?.message || String(err),
            }),
          );
        }
        const responseHeaders = buildArtifactHeaders(upstreamResponse.headers, {
          cacheStatus: "MISS",
          prefix: parsed.prefix,
          isImmutable: parsed.isImmutable,
          isMetadata: parsed.isMetadata,
          status: upstreamResponse.status,
        });
        return new Response(clientBytes, {
          status: upstreamResponse.status,
          headers: responseHeaders,
        });
      }

      const bypassHeaders = buildArtifactHeaders(upstreamResponse.headers, {
        cacheStatus: "BYPASS",
        prefix: parsed.prefix,
        isImmutable: parsed.isImmutable,
        isMetadata: parsed.isMetadata,
        status: upstreamResponse.status,
      });
      const responseBody =
        method === "HEAD" || !upstreamResponse.body
          ? null
          : createBoundedPassThroughStream(upstreamResponse.body, effectiveClientLimit);
      return new Response(responseBody, {
        status: upstreamResponse.status,
        headers: bypassHeaders,
      });
    } catch (err) {
      console.error(
        JSON.stringify({
          event: "unhandled_mirror_error",
          error: err instanceof Error ? err.message : String(err),
        }),
      );
      return errorResponse(500, "Internal server error", {}, request?.method?.toUpperCase() || "GET");
    }
  };
}

const defaultHandler = createMirrorHandler();

export default {
  fetch(request, env, ctx) {
    return defaultHandler(request, env, ctx);
  },
};
