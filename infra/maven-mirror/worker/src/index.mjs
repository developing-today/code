/**
 * Cloudflare Worker + R2 transparent read-through Maven & Gradle mirror.
 *
 * Supported upstream routes:
 *   /google/*         -> https://dl.google.com/dl/android/maven2/*
 *   /central/*        -> https://repo.maven.apache.org/maven2/*
 *   /gradle-plugins/* -> https://plugins.gradle.org/m2/*
 *   /distributions/*  -> https://services.gradle.org/distributions/*
 *   /health           -> JSON health status
 */

export const UPSTREAMS = Object.freeze({
  google: "https://dl.google.com/dl/android/maven2/",
  central: "https://repo.maven.apache.org/maven2/",
  "gradle-plugins": "https://plugins.gradle.org/m2/",
  distributions: "https://services.gradle.org/distributions/",
});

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
export const MAX_BUFFERED_CACHE_BYTES = 64 * 1024 * 1024; // 64 MiB safe under 128 MiB Worker limit

const CONTROL_OR_WHITESPACE_RE = /[\u0000-\u0020\u007f]/;
const HTML_CONTENT_TYPE_RE = /(?:text\/html|application\/xhtml\+xml)/i;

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
 * Strictly validate and decode a request URL into an upstream target.
 * Rejects query smuggling, path traversal (including encoded/double-encoded),
 * backslashes, empty segments, control characters, and unknown prefixes.
 */
export function parseMirrorRequest(requestUrl) {
  let rawPathFromInput = null;
  if (typeof requestUrl === "string") {
    const schemeEnd = requestUrl.indexOf("://");
    if (schemeEnd !== -1) {
      const pathStart = requestUrl.indexOf("/", schemeEnd + 3);
      if (pathStart !== -1) {
        const queryIdx = requestUrl.indexOf("?", pathStart);
        const hashIdx = requestUrl.indexOf("#", pathStart);
        let pathEnd = requestUrl.length;
        if (queryIdx !== -1) pathEnd = Math.min(pathEnd, queryIdx);
        if (hashIdx !== -1) pathEnd = Math.min(pathEnd, hashIdx);
        rawPathFromInput = requestUrl.slice(pathStart, pathEnd);
      }
    }
  }

  let url;
  try {
    url = requestUrl instanceof URL ? requestUrl : new URL(requestUrl);
  } catch {
    return { ok: false, status: 400, error: "Invalid request URL" };
  }

  // Reject any query string to prevent cache poisoning / query smuggling.
  if (url.search !== "") {
    return { ok: false, status: 400, error: "Query strings are not allowed" };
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
  const checkCandidatePath = (candidate) => {
    if (candidate.includes("\\") || candidate.includes("\0") || CONTROL_OR_WHITESPACE_RE.test(candidate)) {
      return { ok: false, status: 400, error: "Invalid characters in decoded path" };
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
  if (normalizedSegments.some((seg) => seg === "" || seg === "." || seg === "..")) {
    return { ok: false, status: 400, error: "Invalid artifact path segments" };
  }

  // Final defense-in-depth: verify resolved upstream URL remains under upstreamBase.
  const upstreamUrl = new URL(relativePath, upstreamBase).toString();
  if (!upstreamUrl.startsWith(upstreamBase)) {
    return { ok: false, status: 400, error: "Resolved upstream URL escapes allowlist" };
  }

  const metadata = isMetadataPath(relativePath);
  const immutable = isImmutablePath(relativePath);

  return {
    ok: true,
    kind: "artifact",
    prefix,
    relativePath,
    r2Key: `${prefix}/${relativePath}`,
    upstreamUrl,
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

function isHtmlContentType(contentType) {
  return typeof contentType === "string" && HTML_CONTENT_TYPE_RE.test(contentType);
}

function defaultSleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function errorResponse(status, message, extraHeaders = {}) {
  return new Response(JSON.stringify({ error: message }), {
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

  if (status === 200 && isImmutable && !isHtmlContentType(contentType)) {
    headers.set("Cache-Control", IMMUTABLE_CACHE_CONTROL);
  } else if (status === 200 && isMetadata && !isHtmlContentType(contentType)) {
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

async function fetchWithRetry(url, method, options) {
  const {
    fetchImpl,
    sleepImpl,
    maxRetries,
    baseDelayMs,
    maxRetryDelayMs,
  } = options;

  let lastResponse = null;
  let lastError = null;

  for (let attempt = 0; attempt <= maxRetries; attempt++) {
    try {
      const response = await fetchImpl(url, {
        method,
        headers: {
          "User-Agent": "id-maven-mirror/1.0 (+https://github.com/developing-today/code)",
        },
        redirect: "follow",
      });

      if (!isRetryableStatus(response.status) || attempt === maxRetries) {
        return response;
      }

      lastResponse = response;
      // Drain body before retrying so connections can be reused.
      if (response.body) {
        try {
          await response.body.cancel();
        } catch {
          // ignore cancel errors
        }
      }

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

async function readStreamWithLimit(stream, maxBytes) {
  const reader = stream.getReader();
  const chunks = [];
  let total = 0;

  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > maxBytes) {
      try {
        await reader.cancel();
      } catch {
        // ignore
      }
      return null;
    }
    chunks.push(value);
  }

  const out = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return out.buffer;
}

async function storeInR2(bucket, r2Key, stream, upstreamResponse, parsed, nowMs) {
  const contentType = upstreamResponse.headers.get("Content-Type") || "application/octet-stream";
  const contentLengthHeader = upstreamResponse.headers.get("Content-Length");
  const contentLength = contentLengthHeader ? Number(contentLengthHeader) : NaN;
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

  // Prefer streaming through FixedLengthStream when available (Workers runtime)
  // and Content-Length is known, keeping memory usage constant for large archives.
  if (
    typeof globalThis.FixedLengthStream === "function" &&
    Number.isInteger(contentLength) &&
    contentLength >= 0
  ) {
    const fixed = new globalThis.FixedLengthStream(contentLength);
    const pipePromise = stream.pipeTo(fixed.writable);
    await Promise.all([
      bucket.put(r2Key, fixed.readable, { httpMetadata, customMetadata }),
      pipePromise,
    ]);
    return;
  }

  // Fallback: buffer up to MAX_BUFFERED_CACHE_BYTES (safe under 128 MiB limit).
  if (Number.isFinite(contentLength) && contentLength > MAX_BUFFERED_CACHE_BYTES) {
    try {
      await stream.cancel();
    } catch {
      // ignore
    }
    return;
  }

  const buffer = await readStreamWithLimit(stream, MAX_BUFFERED_CACHE_BYTES);
  if (buffer === null) {
    return;
  }
  await bucket.put(r2Key, buffer, { httpMetadata, customMetadata });
}

/**
 * Create a testable request handler with injectable fetch/sleep/clock options.
 */
export function createMirrorHandler(defaults = {}) {
  const fetchImpl = defaults.fetchImpl ?? ((...args) => globalThis.fetch(...args));
  const sleepImpl = defaults.sleepImpl ?? defaultSleep;
  const nowImpl = defaults.nowImpl ?? (() => Date.now());
  const maxRetries = defaults.maxRetries ?? DEFAULT_MAX_RETRIES;
  const baseDelayMs = defaults.baseDelayMs ?? DEFAULT_BASE_DELAY_MS;
  const maxRetryDelayMs = defaults.maxRetryDelayMs ?? DEFAULT_MAX_RETRY_DELAY_MS;

  return async function handleRequest(request, env, ctx) {
    const method = request.method.toUpperCase();
    if (method !== "GET" && method !== "HEAD") {
      return errorResponse(405, "Method not allowed", { Allow: "GET, HEAD" });
    }

    const parsed = parseMirrorRequest(request.url);
    if (!parsed.ok) {
      return errorResponse(parsed.status, parsed.error);
    }

    if (parsed.kind === "health") {
      const payload = JSON.stringify({
        status: "ok",
        service: "id-maven-mirror",
        r2Bound: Boolean(env?.MAVEN_CACHE),
        upstreams: Object.keys(UPSTREAMS),
      });
      return new Response(method === "HEAD" ? null : payload, {
        status: 200,
        headers: {
          "Content-Type": "application/json; charset=utf-8",
          "Cache-Control": "no-store",
        },
      });
    }

    const bucket = env?.MAVEN_CACHE;
    const nowMs = nowImpl();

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

    // 2. Cache miss (or non-cacheable path): fetch from upstream with retry/backoff.
    let upstreamResponse;
    try {
      upstreamResponse = await fetchWithRetry(parsed.upstreamUrl, method, {
        fetchImpl,
        sleepImpl,
        maxRetries,
        baseDelayMs,
        maxRetryDelayMs,
      });
    } catch (err) {
      return errorResponse(502, `Upstream fetch failed: ${err?.message || String(err)}`, {
        "X-Mirror-Upstream": parsed.prefix,
      });
    }

    const upstreamContentType = upstreamResponse.headers.get("Content-Type");
    const shouldCache =
      method === "GET" &&
      Boolean(bucket) &&
      parsed.cacheable &&
      upstreamResponse.status === 200 &&
      !isHtmlContentType(upstreamContentType) &&
      upstreamResponse.body !== null;

    const cacheStatus = shouldCache ? "MISS" : "BYPASS";

    const responseHeaders = buildArtifactHeaders(upstreamResponse.headers, {
      cacheStatus,
      prefix: parsed.prefix,
      isImmutable: parsed.isImmutable,
      isMetadata: parsed.isMetadata,
      status: upstreamResponse.status,
    });

    if (shouldCache) {
      if (ctx && typeof ctx.waitUntil === "function") {
        const [clientStream, cacheStream] = upstreamResponse.body.tee();
        const putPromise = storeInR2(bucket, parsed.r2Key, cacheStream, upstreamResponse, parsed, nowMs).catch(
          (err) => {
            console.error(`Failed to cache ${parsed.r2Key} in R2:`, err);
          },
        );
        ctx.waitUntil(putPromise);
        return new Response(clientStream, {
          status: upstreamResponse.status,
          headers: responseHeaders,
        });
      }

      const [clientStream, cacheStream] = upstreamResponse.body.tee();
      const [clientBytes] = await Promise.all([
        new Response(clientStream).arrayBuffer(),
        storeInR2(bucket, parsed.r2Key, cacheStream, upstreamResponse, parsed, nowMs).catch((err) => {
          console.error(`Failed to cache ${parsed.r2Key} in R2:`, err);
        }),
      ]);
      return new Response(clientBytes, {
        status: upstreamResponse.status,
        headers: responseHeaders,
      });
    }

    return new Response(method === "HEAD" ? null : upstreamResponse.body, {
      status: upstreamResponse.status,
      headers: responseHeaders,
    });
  };
}

const defaultHandler = createMirrorHandler();

export default {
  fetch(request, env, ctx) {
    return defaultHandler(request, env, ctx);
  },
};
