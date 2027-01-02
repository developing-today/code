import { describe, it } from "node:test";
import assert from "node:assert/strict";

import worker, {
  ALLOWED_UPSTREAM_HOSTS,
  IMMUTABLE_CACHE_CONTROL,
  MAX_BUFFERED_CACHE_BYTES,
  MAX_DISTRIBUTION_BYTES,
  MAX_MAVEN_BYTES,
  MAX_PATH_SEGMENTS,
  MAX_R2_KEY_BYTES,
  MAX_REDIRECT_HOPS,
  METADATA_CACHE_CONTROL,
  METADATA_TTL_SECONDS,
  UPSTREAMS,
  WWW_AUTHENTICATE_HEADER,
  createMirrorHandler,
  extractAuthToken,
  isImmutablePath,
  isMetadataPath,
  parseMirrorRequest,
  timingSafeTokenEqual,
  validateUpstreamRedirectUrl,
} from "../src/index.mjs";

const TEST_TOKEN = "test-mirror-secret-token-2026";

function authedRequest(url, init = {}) {
  const headers = new Headers(init.headers);
  if (!headers.has("Authorization")) {
    headers.set("Authorization", `Bearer ${TEST_TOKEN}`);
  }
  return new Request(url, { ...init, headers });
}

function createFakeR2() {
  const store = new Map();
  const calls = { get: 0, head: 0, put: 0 };

  function toReadableStream(uint8) {
    return new ReadableStream({
      start(controller) {
        controller.enqueue(uint8.slice());
        controller.close();
      },
    });
  }

  return {
    store,
    calls,
    async get(key) {
      calls.get += 1;
      const entry = store.get(key);
      if (!entry) return null;
      return {
        key,
        body: toReadableStream(entry.bytes),
        size: entry.bytes.byteLength,
        httpMetadata: entry.httpMetadata,
        customMetadata: entry.customMetadata,
        httpEtag: entry.httpEtag,
        uploaded: entry.uploaded,
      };
    },
    async head(key) {
      calls.head += 1;
      const entry = store.get(key);
      if (!entry) return null;
      return {
        key,
        size: entry.bytes.byteLength,
        httpMetadata: entry.httpMetadata,
        customMetadata: entry.customMetadata,
        httpEtag: entry.httpEtag,
        uploaded: entry.uploaded,
      };
    },
    async put(key, value, options = {}) {
      calls.put += 1;
      let bytes;
      if (value instanceof ArrayBuffer) {
        bytes = new Uint8Array(value);
      } else if (ArrayBuffer.isView(value)) {
        bytes = new Uint8Array(value.buffer.slice(value.byteOffset, value.byteOffset + value.byteLength));
      } else if (value instanceof ReadableStream) {
        const ab = await new Response(value).arrayBuffer();
        bytes = new Uint8Array(ab);
      } else if (typeof value === "string") {
        bytes = new TextEncoder().encode(value);
      } else {
        throw new TypeError(`Unsupported R2 put value type: ${typeof value}`);
      }
      store.set(key, {
        bytes,
        httpMetadata: options.httpMetadata ?? {},
        customMetadata: options.customMetadata ?? {},
        httpEtag: options.customMetadata?.upstreamEtag ?? `"fake-${bytes.byteLength}"`,
        uploaded: new Date(),
      });
    },
  };
}

function createFakeCtx() {
  const pending = [];
  return {
    waitUntil(promise) {
      pending.push(Promise.resolve(promise));
    },
    async flush() {
      await Promise.all(pending);
    },
  };
}

/**
 * Minimal Workers-compatible FixedLengthStream test double that errors both
 * writable and readable when written byte count differs from expectedLength.
 */
class FakeFixedLengthStream {
  constructor(expectedLength) {
    let written = 0;
    const ts = new TransformStream({
      transform(chunk, controller) {
        const bytes = chunk instanceof Uint8Array ? chunk : new Uint8Array(chunk);
        written += bytes.byteLength;
        if (written > expectedLength) {
          controller.error(new TypeError(`FixedLengthStream overflow: ${written} > ${expectedLength}`));
          return;
        }
        controller.enqueue(bytes);
      },
      flush(controller) {
        if (written !== expectedLength) {
          controller.error(new TypeError(`FixedLengthStream short write: ${written} !== ${expectedLength}`));
        }
      },
    });
    this.readable = ts.readable;
    this.writable = ts.writable;
  }
}

function streamFromChunks(chunks) {
  return new ReadableStream({
    start(controller) {
      for (const chunk of chunks) {
        controller.enqueue(chunk);
      }
      controller.close();
    },
  });
}

describe("parseMirrorRequest & artifact classification", () => {
  it("maps all 4 allowlisted prefixes to expected upstream URLs", () => {
    const cases = [
      ["/google/androidx/core/core/1.15.0/core-1.15.0.aar", "https://dl.google.com/dl/android/maven2/androidx/core/core/1.15.0/core-1.15.0.aar", "google"],
      ["/central/junit/junit/4.13.2/junit-4.13.2.jar", "https://repo.maven.apache.org/maven2/junit/junit/4.13.2/junit-4.13.2.jar", "central"],
      ["/gradle-plugins/org/jetbrains/kotlin/android/org.jetbrains.kotlin.android.gradle.plugin/2.5.0/plugin-2.5.0.pom", "https://plugins.gradle.org/m2/org/jetbrains/kotlin/android/org.jetbrains.kotlin.android.gradle.plugin/2.5.0/plugin-2.5.0.pom", "gradle-plugins"],
      ["/distributions/gradle-8.13-bin.zip", "https://services.gradle.org/distributions/gradle-8.13-bin.zip", "distributions"],
    ];

    for (const [path, expectedUrl, expectedPrefix] of cases) {
      const parsed = parseMirrorRequest(`https://mirror.example${path}`);
      assert.equal(parsed.ok, true, `Expected ${path} to parse`);
      assert.equal(parsed.kind, "artifact");
      assert.equal(parsed.prefix, expectedPrefix);
      assert.equal(parsed.upstreamUrl, expectedUrl);
      assert.equal(parsed.isImmutable, true);
      assert.equal(parsed.isMetadata, false);
    }
  });

  it("classifies immutable extensions and treats maven-metadata.xml* as mutable metadata", () => {
    for (const ext of [".jar", ".aar", ".pom", ".module", ".zip", ".sha1", ".sha256", ".sha512", ".md5"]) {
      assert.equal(isImmutablePath(`org/example/lib/1.0/lib-1.0${ext}`), true, ext);
    }
    for (const name of [
      "maven-metadata.xml",
      "maven-metadata.xml.sha1",
      "maven-metadata.xml.sha256",
      "maven-metadata.xml.sha512",
      "maven-metadata.xml.md5",
    ]) {
      assert.equal(isMetadataPath(`org/example/lib/${name}`), true, name);
      assert.equal(isImmutablePath(`org/example/lib/${name}`), false, name);
    }
  });

  it("rejects traversal, encoded traversal, query smuggling, backslashes, and unknown prefixes", () => {
    const badUrls = [
      "https://mirror.example/central/../../etc/passwd",
      "https://mirror.example/central/%2e%2e/secret.jar",
      "https://mirror.example/central/%252e%252e/secret.jar",
      "https://mirror.example/central/%25252e%25252e/secret.jar",
      "https://mirror.example/central/a%25252fb.jar",
      "https://mirror.example/central/a%2525255cb.jar",
      "https://mirror.example/central/" + "%25".repeat(9) + "2e.jar",
      "https://mirror.example/central/a/./b.jar",
      "https://mirror.example/central/a//b.jar",
      "https://mirror.example/central/a\\b.jar",
      "https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.jar?token=leak",
      "https://mirror.example/google/",
      "https://mirror.example/central/bad%ZZ.jar",
    ];
    for (const url of badUrls) {
      const parsed = parseMirrorRequest(url);
      assert.equal(parsed.ok, false, `Expected reject for ${url}`);
      assert.equal(parsed.status, 400, `Expected 400 for ${url}`);
    }

    const unknownPrefix = parseMirrorRequest("https://mirror.example/jitpack/com/foo/bar/1.0/bar-1.0.jar");
    assert.equal(unknownPrefix.ok, false);
    assert.equal(unknownPrefix.status, 404);
  });

  it("stops authority scan before #/? and rejects URL fragments (including #foo=/health)", () => {
    const fragmentUrls = [
      "https://mirror.example#foo=/health",
      "https://mirror.example/health#frag",
      "https://mirror.example/health#",
      "https://mirror.example?foo=/health",
      "https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.pom#section",
      new URL("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.pom#section"),
    ];
    for (const url of fragmentUrls) {
      const parsed = parseMirrorRequest(url);
      assert.equal(parsed.ok, false, `Expected reject for ${String(url)}`);
      assert.equal(parsed.status, 400, `Expected 400 for ${String(url)}`);
      assert.notEqual(parsed.kind, "health");
    }
  });

  it("enforces MAX_PATH_SEGMENTS (<=64) and MAX_R2_KEY_BYTES (<=512 UTF-8 bytes)", () => {
    // 64 total segments (prefix + 63 short segments) must succeed
    const segs64 = Array.from({ length: 62 }, (_, i) => `s${i}`).join("/") + "/a.pom";
    const ok64 = parseMirrorRequest(`https://mirror.example/central/${segs64}`);
    assert.equal(ok64.ok, true, "64 total segments should be accepted");

    // 65 total segments and 151 segments must be rejected with 400
    const segs65 = Array.from({ length: 63 }, (_, i) => `s${i}`).join("/") + "/a.pom";
    const bad65 = parseMirrorRequest(`https://mirror.example/central/${segs65}`);
    assert.equal(bad65.ok, false);
    assert.equal(bad65.status, 400);

    const segs151 = Array.from({ length: 149 }, (_, i) => `d${i}`).join("/") + "/a.jar";
    const bad151 = parseMirrorRequest(`https://mirror.example/central/${segs151}`);
    assert.equal(bad151.ok, false);
    assert.equal(bad151.status, 400);

    // Exact 512-byte R2 key ("central/" is 8 bytes + 500 'a' + ".jar" = 512 bytes) succeeds
    const exact512 = `https://mirror.example/central/${"a".repeat(500)}.jar`;
    const ok512 = parseMirrorRequest(exact512);
    assert.equal(ok512.ok, true, "512-byte R2 key should be accepted");
    assert.equal(new TextEncoder().encode(ok512.r2Key).byteLength, 512);

    // 513-byte R2 key and 2013-byte path rejected with 400
    const bad513 = parseMirrorRequest(`https://mirror.example/central/${"a".repeat(501)}.jar`);
    assert.equal(bad513.ok, false);
    assert.equal(bad513.status, 400);

    const bad2013 = parseMirrorRequest(`https://mirror.example/central/${"x".repeat(2000)}.jar`);
    assert.equal(bad2013.ok, false);
    assert.equal(bad2013.status, 400);

    // Multi-byte UTF-8 path exceeding 512 UTF-8 bytes even with <512 JS chars
    const utf8Over = parseMirrorRequest(`https://mirror.example/central/${"é".repeat(260)}.jar`);
    assert.equal(utf8Over.ok, false);
    assert.equal(utf8Over.status, 400);
  });

  it("rejects colons (raw or percent-encoded) in Maven/Gradle path segments to prevent scheme-relative aliasing", () => {
    const colonUrls = [
      "https://mirror.example/central/https:foo.jar",
      "https://mirror.example/central/https%3Afoo.jar",
      "https://mirror.example/central/https%253afoo.jar",
      "https://mirror.example/google/org/a:b/1.0/artifact.pom",
      "https://mirror.example/distributions/http:gradle-8.14.4-bin.zip",
    ];
    for (const url of colonUrls) {
      const parsed = parseMirrorRequest(url);
      assert.equal(parsed.ok, false, `Expected colon reject for ${url}`);
      assert.equal(parsed.status, 400, `Expected 400 for ${url}`);
    }
  });

  it("classifies percent-encoded maven-metadata paths against decoded text so they are never cached as immutable", () => {
    const encodedMetadataUrls = [
      "https://mirror.example/central/junit/junit/maven-metadata%2exml.sha256",
      "https://mirror.example/central/junit/junit/maven-metadata%2exml",
      "https://mirror.example/central/junit/junit/maven-metadata.xml%2esha1",
      "https://mirror.example/central/junit/junit/maven-metadata%2Exml%2Emd5",
    ];
    for (const url of encodedMetadataUrls) {
      const parsed = parseMirrorRequest(url);
      assert.equal(parsed.ok, true, `Expected parse ok for ${url}`);
      assert.equal(parsed.isMetadata, true, `Expected isMetadata=true for ${url}`);
      assert.equal(parsed.isImmutable, false, `Expected isImmutable=false for ${url}`);
    }
  });
});

describe("authentication & fail-closed behavior", () => {
  it("keeps /health public with minimal JSON payload for GET and HEAD even without MIRROR_AUTH_TOKEN", async () => {
    const res = await worker.fetch(new Request("https://mirror.example/health"), {}, createFakeCtx());
    assert.equal(res.status, 200);
    assert.match(res.headers.get("Content-Type") || "", /application\/json/);
    const body = await res.json();
    assert.deepEqual(body, { ok: true, service: "id-maven-mirror" });

    const headRes = await worker.fetch(
      new Request("https://mirror.example/health", { method: "HEAD" }),
      {},
      createFakeCtx(),
    );
    assert.equal(headRes.status, 200);
    assert.equal(await headRes.text(), "");
  });

  it("fails closed with 503 on artifact routes when MIRROR_AUTH_TOKEN is unset", async () => {
    let upstreamCalled = false;
    const handler = createMirrorHandler({
      fetchImpl: async () => {
        upstreamCalled = true;
        return new Response("should-not-run", { status: 200 });
      },
    });

    for (const path of [
      "/google/androidx/core/core/1.15.0/core-1.15.0.pom",
      "/central/junit/junit/4.13.2/junit-4.13.2.pom",
      "/gradle-plugins/org/test/plugin.pom",
      "/distributions/gradle-8.13-bin.zip",
    ]) {
      const res = await handler(
        new Request(`https://mirror.example${path}`),
        { MAVEN_CACHE: createFakeR2() },
        createFakeCtx(),
      );
      assert.equal(res.status, 503, path);
      assert.equal(res.headers.get("Cache-Control"), "no-store");
    }
    assert.equal(upstreamCalled, false);
  });

  it("returns 401 with WWW-Authenticate on missing, malformed, or wrong credentials", async () => {
    let upstreamCalled = false;
    const handler = createMirrorHandler({
      fetchImpl: async () => {
        upstreamCalled = true;
        return new Response("should-not-run", { status: 200 });
      },
    });

    const badHeaders = [
      {},
      { Authorization: "Bearer wrong-token" },
      { Authorization: "Bearer " },
      { Authorization: "Bearer extra whitespace token" },
      { Authorization: `Basic ${btoa("gradle:wrong-token")}` },
      { Authorization: `Basic ${btoa("gradle:")}` },
      { Authorization: `Basic ${btoa("no-colon-here")}` },
      { Authorization: "Basic !!!not-base64!!!" },
      { Authorization: "Digest foo=bar" },
    ];

    for (const headers of badHeaders) {
      const res = await handler(
        new Request("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.pom", { headers }),
        { MAVEN_CACHE: createFakeR2(), MIRROR_AUTH_TOKEN: TEST_TOKEN },
        createFakeCtx(),
      );
      assert.equal(res.status, 401, JSON.stringify(headers));
      assert.equal(res.headers.get("WWW-Authenticate"), WWW_AUTHENTICATE_HEADER);
      assert.equal(res.headers.get("Cache-Control"), "no-store");
    }
    assert.equal(upstreamCalled, false);
  });

  it("accepts Bearer auth and HTTP Basic auth (password == token) without forwarding auth header upstream", async () => {
    const r2 = createFakeR2();
    const seenHeaders = [];
    const handler = createMirrorHandler({
      fetchImpl: async (_url, init) => {
        seenHeaders.push(new Headers(init?.headers));
        return new Response("<project/>", {
          status: 200,
          headers: { "Content-Type": "application/xml", "Content-Length": "10" },
        });
      },
    });

    // Bearer auth
    const ctx1 = createFakeCtx();
    const bearerRes = await handler(
      authedRequest("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.pom"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      ctx1,
    );
    assert.equal(bearerRes.status, 200);
    assert.equal(await bearerRes.text(), "<project/>");
    await ctx1.flush();
    assert.equal(seenHeaders[0].get("Authorization"), null, "Must never forward client auth upstream");

    // HTTP Basic auth (password == token, arbitrary username, including colon in password edge case)
    const tokenWithColon = "prefix:suffix-token";
    const basicCreds = btoa(`mirror-user:${tokenWithColon}`);
    assert.equal(extractAuthToken(`Basic ${basicCreds}`), tokenWithColon);

    const basicRes = await handler(
      new Request("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.pom", {
        headers: { Authorization: `Basic ${basicCreds}` },
      }),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: tokenWithColon },
      createFakeCtx(),
    );
    assert.equal(basicRes.status, 200);
    assert.equal(basicRes.headers.get("X-Mirror-Cache"), "HIT");
    assert.equal(await basicRes.text(), "<project/>");
  });

  it("supports explicit ALLOW_UNAUTHENTICATED_TESTS=1 only when MIRROR_AUTH_TOKEN is unset", async () => {
    const handler = createMirrorHandler({
      fetchImpl: async () => new Response("ok", { status: 200, headers: { "Content-Length": "2" } }),
    });
    const res = await handler(
      new Request("https://mirror.example/central/a/b/1.0/b-1.0.pom"),
      { MAVEN_CACHE: createFakeR2(), ALLOW_UNAUTHENTICATED_TESTS: "1" },
      createFakeCtx(),
    );
    assert.equal(res.status, 200);
    assert.equal(await res.text(), "ok");
  });

  it("compares tokens in constant time via timingSafeTokenEqual", async () => {
    assert.equal(await timingSafeTokenEqual("alpha-123", "alpha-123"), true);
    assert.equal(await timingSafeTokenEqual("alpha-123", "alpha-124"), false);
    assert.equal(await timingSafeTokenEqual("short", "much-longer-token"), false);
    assert.equal(await timingSafeTokenEqual("", ""), false);
  });
});

describe("safe manual redirect validation (anti-SSRF)", () => {
  it("follows allowlisted HTTPS redirects across CDN hops (e.g., services.gradle.org -> github.com -> release-assets)", async () => {
    const r2 = createFakeR2();
    const visited = [];
    const handler = createMirrorHandler({
      fetchImpl: async (url, init) => {
        assert.equal(init.redirect, "manual", "Must always use manual redirect mode");
        visited.push(url);
        if (url === "https://services.gradle.org/distributions/gradle-8.13-bin.zip") {
          return new Response(null, {
            status: 307,
            headers: { Location: "https://github.com/gradle/gradle-distributions/releases/download/v8.13.0/gradle-8.13-bin.zip" },
          });
        }
        if (url.startsWith("https://github.com/")) {
          return new Response(null, {
            status: 302,
            headers: { Location: "https://release-assets.githubusercontent.com/assets/gradle-8.13-bin.zip?sig=ok" },
          });
        }
        return new Response("PK-zip-bytes", {
          status: 200,
          headers: { "Content-Type": "application/zip", "Content-Length": "12" },
        });
      },
    });

    const ctx = createFakeCtx();
    const res = await handler(
      authedRequest("https://mirror.example/distributions/gradle-8.13-bin.zip"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      ctx,
    );
    assert.equal(res.status, 200);
    assert.equal(await res.text(), "PK-zip-bytes");
    await ctx.flush();
    assert.equal(visited.length, 3);
    assert.equal(r2.calls.put, 1);
  });

  it("blocks off-allowlist host, non-HTTPS, private IP, credentialed, and non-443 redirects with 502", async () => {
    const maliciousTargets = [
      "https://evil.example.com/malicious.jar",
      "http://repo.maven.apache.org/maven2/junit/junit/4.13.2/junit-4.13.2.jar",
      "https://169.254.169.254/latest/meta-data/",
      "https://127.0.0.1/internal",
      "https://[::1]/internal",
      "https://localhost/internal",
      "https://metadata.google.internal/computeMetadata/v1/",
      "https://dl.google.com:8443/dl/android/maven2/x.jar",
      "https://user:pass@dl.google.com/dl/android/maven2/x.jar",
      "//evil.example.com/protocol-relative.jar",
      "file:///etc/passwd",
    ];

    for (const location of maliciousTargets) {
      const check = validateUpstreamRedirectUrl(location, "https://services.gradle.org/distributions/gradle-8.13-bin.zip");
      assert.equal(check.ok, false, `Expected validateUpstreamRedirectUrl to reject ${location}`);

      let calls = 0;
      const r2 = createFakeR2();
      const handler = createMirrorHandler({
        maxRetries: 2,
        sleepImpl: async () => {},
        fetchImpl: async () => {
          calls += 1;
          return new Response(null, { status: 302, headers: { Location: location } });
        },
      });
      const res = await handler(
        authedRequest("https://mirror.example/distributions/gradle-8.13-bin.zip"),
        { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
        createFakeCtx(),
      );
      assert.equal(res.status, 502, `Expected 502 for redirect to ${location}`);
      assert.equal(calls, 1, `Should not follow or retry blocked redirect to ${location}`);
      assert.equal(r2.calls.put, 0);
    }
  });

  it("blocks redirect chains exceeding MAX_REDIRECT_HOPS (5) with 502", async () => {
    let hops = 0;
    const handler = createMirrorHandler({
      fetchImpl: async () => {
        hops += 1;
        return new Response(null, {
          status: 302,
          headers: { Location: `https://downloads.gradle.org/hop-${hops}` },
        });
      },
    });
    const res = await handler(
      authedRequest("https://mirror.example/distributions/gradle-8.13-bin.zip"),
      { MAVEN_CACHE: createFakeR2(), MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(res.status, 502);
    assert.equal(hops, MAX_REDIRECT_HOPS + 1);
  });

  it("includes every required Maven/Gradle/GitHub CDN host in ALLOWED_UPSTREAM_HOSTS", () => {
    for (const host of [
      "dl.google.com",
      "repo.maven.apache.org",
      "repo1.maven.org",
      "plugins.gradle.org",
      "plugins-artifacts.gradle.org",
      "services.gradle.org",
      "downloads.gradle.org",
      "downloads.gradle-dn.com",
      "objects.githubusercontent.com",
      "github.com",
      "release-assets.githubusercontent.com",
    ]) {
      assert.ok(ALLOWED_UPSTREAM_HOSTS.includes(host), `Missing host: ${host}`);
    }
  });
});

describe("size limits, large-file streaming & integrity safety", () => {
  it("exports expected production limits (64 MiB Maven, 256 MiB distributions, 32 MiB buffered cap, 64 segs, 512B R2 key)", () => {
    assert.equal(MAX_MAVEN_BYTES, 64 * 1024 * 1024);
    assert.equal(MAX_DISTRIBUTION_BYTES, 256 * 1024 * 1024);
    assert.equal(MAX_BUFFERED_CACHE_BYTES, 32 * 1024 * 1024);
    assert.equal(MAX_PATH_SEGMENTS, 64);
    assert.equal(MAX_R2_KEY_BYTES, 512);
  });

  it("rejects Maven responses with Content-Length > MAX_MAVEN_BYTES and distribution responses > MAX_DISTRIBUTION_BYTES with 502", async () => {
    const r2 = createFakeR2();
    const handler = createMirrorHandler({
      maxMavenBytes: 1024,
      maxDistributionBytes: 4096,
      maxBufferedCacheBytes: 1024,
      fetchImpl: async (url) => {
        const oversize = url.includes("distributions") ? 4097 : 1025;
        return new Response(new Uint8Array(10), {
          status: 200,
          headers: { "Content-Type": "application/octet-stream", "Content-Length": String(oversize) },
        });
      },
    });

    const mavenRes = await handler(
      authedRequest("https://mirror.example/central/org/huge/1.0/huge-1.0.jar"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(mavenRes.status, 502);
    assert.equal(r2.calls.put, 0);

    const distRes = await handler(
      authedRequest("https://mirror.example/distributions/gradle-8.13-bin.zip"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(distRes.status, 502);
    assert.equal(r2.calls.put, 0);
  });

  it("streams >64 MiB known-length distributions directly to R2 via FixedLengthStream without RAM buffering", async () => {
    const r2 = createFakeR2();
    const payload = new Uint8Array(2048);
    payload.fill(0x5a);

    const handler = createMirrorHandler({
      maxMavenBytes: 1024,
      maxBufferedCacheBytes: 1024,
      maxDistributionBytes: 4096,
      FixedLengthStream: FakeFixedLengthStream,
      fetchImpl: async () =>
        new Response(streamFromChunks([payload.slice(0, 1024), payload.slice(1024)]), {
          status: 200,
          headers: {
            "Content-Type": "application/zip",
            "Content-Length": String(payload.byteLength),
          },
        }),
    });

    const res = await handler(
      authedRequest("https://mirror.example/distributions/gradle-8.13-bin.zip"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(res.status, 200);
    assert.equal(res.headers.get("X-Mirror-Cache"), "MISS");
    assert.equal(res.headers.get("Cache-Control"), IMMUTABLE_CACHE_CONTROL);
    const bytes = new Uint8Array(await res.arrayBuffer());
    assert.deepEqual(bytes, payload);
    assert.equal(r2.calls.put, 1);
    assert.equal(r2.store.get("distributions/gradle-8.13-bin.zip").bytes.byteLength, 2048);
  });

  it("aborts R2 write and returns 502 if a large FixedLengthStream distribution is truncated upstream", async () => {
    const r2 = createFakeR2();
    const truncated = new Uint8Array(1500);
    truncated.fill(0x41);

    const handler = createMirrorHandler({
      maxMavenBytes: 1024,
      maxBufferedCacheBytes: 1024,
      maxDistributionBytes: 4096,
      FixedLengthStream: FakeFixedLengthStream,
      fetchImpl: async () =>
        new Response(streamFromChunks([truncated]), {
          status: 200,
          headers: {
            "Content-Type": "application/zip",
            "Content-Length": "2048", // declares 2048, only sends 1500
          },
        }),
    });

    const res = await handler(
      authedRequest("https://mirror.example/distributions/gradle-8.13-bin.zip"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(res.status, 502);
    assert.equal(r2.store.has("distributions/gradle-8.13-bin.zip"), false, "Must never commit truncated object to R2");
  });

  it("passes through unknown-length chunked responses exceeding buffered cache cap without OOM or truncated R2 writes", async () => {
    const r2 = createFakeR2();
    const chunkA = new Uint8Array(700).fill(1);
    const chunkB = new Uint8Array(700).fill(2);
    const chunkC = new Uint8Array(700).fill(3);
    const expected = new Uint8Array(2100);
    expected.set(chunkA, 0);
    expected.set(chunkB, 700);
    expected.set(chunkC, 1400);

    const handler = createMirrorHandler({
      maxMavenBytes: 1024,
      maxBufferedCacheBytes: 1024,
      maxDistributionBytes: 4096,
      fetchImpl: async () =>
        new Response(streamFromChunks([chunkA, chunkB, chunkC]), {
          status: 200,
          headers: { "Content-Type": "application/zip" }, // unknown Content-Length (chunked)
        }),
    });

    // With ctx.waitUntil
    const ctx = createFakeCtx();
    const res1 = await handler(
      authedRequest("https://mirror.example/distributions/gradle-chunked.zip"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      ctx,
    );
    assert.equal(res1.status, 200);
    const got1 = new Uint8Array(await res1.arrayBuffer());
    await ctx.flush();
    assert.deepEqual(got1, expected);
    assert.equal(r2.calls.put, 0, "Must never store truncated or >cap unknown-length object in R2");

    // Without ctx.waitUntil
    const res2 = await handler(
      authedRequest("https://mirror.example/distributions/gradle-chunked.zip"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      undefined,
    );
    assert.equal(res2.status, 200);
    assert.equal(res2.headers.get("X-Mirror-Cache"), "BYPASS");
    const got2 = new Uint8Array(await res2.arrayBuffer());
    assert.deepEqual(got2, expected);
    assert.equal(r2.calls.put, 0);
  });

  it("refuses to store known-length small artifacts whose actual stream is truncated", async () => {
    const r2 = createFakeR2();
    const handler = createMirrorHandler({
      FixedLengthStream: undefined,
      fetchImpl: async () =>
        new Response(streamFromChunks([new Uint8Array([1, 2, 3])]), {
          status: 200,
          headers: { "Content-Type": "application/java-archive", "Content-Length": "10" },
        }),
    });

    const ctx = createFakeCtx();
    const res = await handler(
      authedRequest("https://mirror.example/central/org/short/1.0/short-1.0.jar"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      ctx,
    );
    await res.arrayBuffer();
    await ctx.flush();
    assert.equal(r2.calls.put, 0, "Truncated response must not be cached in R2");
  });

  it("rejects malformed Content-Length headers with 502", async () => {
    const r2 = createFakeR2();
    const handler = createMirrorHandler({
      fetchImpl: async () =>
        new Response("abc", {
          status: 200,
          headers: { "Content-Type": "application/octet-stream", "Content-Length": "not-a-number" },
        }),
    });
    const res = await handler(
      authedRequest("https://mirror.example/central/org/bad/1.0/bad-1.0.jar"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(res.status, 502);
    assert.equal(r2.calls.put, 0);
  });

  it("aborts runaway unknown-length chunked streams that exceed maxAllowedBytes", async () => {
    const r2 = createFakeR2();
    const handler = createMirrorHandler({
      maxMavenBytes: 1024,
      maxBufferedCacheBytes: 512,
      fetchImpl: async () =>
        new Response(streamFromChunks([new Uint8Array(600), new Uint8Array(600)]), {
          status: 200,
          headers: { "Content-Type": "application/java-archive" },
        }),
    });
    const ctx = createFakeCtx();
    const res = await handler(
      authedRequest("https://mirror.example/central/org/runaway/1.0/runaway-1.0.jar"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      ctx,
    );
    assert.equal(res.status, 200);
    await assert.rejects(() => res.arrayBuffer(), /maximum allowed size/);
    await ctx.flush();
    assert.equal(r2.calls.put, 0);
  });

  it("follows 303 See Other from plugins.gradle.org to plugins-artifacts.gradle.org and rejects authenticated traversal with 400", async () => {
    const r2 = createFakeR2();
    let upstreamCalls = 0;
    const handler = createMirrorHandler({
      fetchImpl: async (url) => {
        upstreamCalls += 1;
        if (url.startsWith("https://plugins.gradle.org/")) {
          return new Response(null, {
            status: 303,
            headers: { Location: "https://plugins-artifacts.gradle.org/plugin/test-1.0.jar" },
          });
        }
        return new Response("jar-data", {
          status: 200,
          headers: { "Content-Type": "application/java-archive", "Content-Length": "8" },
        });
      },
    });

    const travRes = await handler(
      authedRequest("https://mirror.example/central/%252e%252e/secret.jar"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(travRes.status, 400);
    assert.equal(upstreamCalls, 0);

    const ctx = createFakeCtx();
    const okRes = await handler(
      authedRequest("https://mirror.example/gradle-plugins/com/example/test/1.0/test-1.0.jar"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      ctx,
    );
    assert.equal(okRes.status, 200);
    assert.equal(await okRes.text(), "jar-data");
    await ctx.flush();
    assert.equal(upstreamCalls, 2);
    assert.equal(r2.calls.put, 1);
  });

  it("bounds clientStream on lying Content-Length with ctx.waitUntil and prevents R2 caching", async () => {
    for (const FixedLengthStream of [FakeFixedLengthStream, undefined]) {
      const r2 = createFakeR2();
      const handler = createMirrorHandler({
        maxMavenBytes: 1024,
        maxBufferedCacheBytes: 1024,
        FixedLengthStream,
        fetchImpl: async () =>
          new Response(streamFromChunks([new Uint8Array(800), new Uint8Array(800)]), {
            status: 200,
            headers: {
              "Content-Type": "application/java-archive",
              "Content-Length": "100", // lying Content-Length: actual stream is 1600 bytes (> maxMavenBytes)
            },
          }),
      });
      const ctx = createFakeCtx();
      const res = await handler(
        authedRequest("https://mirror.example/central/org/liar/1.0/liar-1.0.jar"),
        { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
        ctx,
      );
      await assert.rejects(() => res.arrayBuffer(), /maximum allowed size/);
      await ctx.flush();
      assert.equal(r2.store.size, 0, "Lying Content-Length must never commit to R2");
    }
  });

  it("returns 502 no-store with 0 R2 puts on lying or truncated Content-Length in non-ctx path", async () => {
    // Lying Content-Length (declares 100, sends 1600 > maxMavenBytes=1024)
    const r2Over = createFakeR2();
    const overHandler = createMirrorHandler({
      maxMavenBytes: 1024,
      maxBufferedCacheBytes: 1024,
      fetchImpl: async () =>
        new Response(streamFromChunks([new Uint8Array(800), new Uint8Array(800)]), {
          status: 200,
          headers: { "Content-Type": "application/java-archive", "Content-Length": "100" },
        }),
    });
    const overRes = await overHandler(
      authedRequest("https://mirror.example/central/org/liar/1.0/liar-1.0.jar"),
      { MAVEN_CACHE: r2Over, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      undefined,
    );
    assert.equal(overRes.status, 502);
    assert.equal(overRes.headers.get("Cache-Control"), "no-store");
    assert.equal(r2Over.calls.put, 0);

    // Truncated Content-Length (declares 100, sends 50)
    const r2Short = createFakeR2();
    const shortHandler = createMirrorHandler({
      maxMavenBytes: 1024,
      maxBufferedCacheBytes: 1024,
      fetchImpl: async () =>
        new Response(streamFromChunks([new Uint8Array(50)]), {
          status: 200,
          headers: { "Content-Type": "application/java-archive", "Content-Length": "100" },
        }),
    });
    const shortRes = await shortHandler(
      authedRequest("https://mirror.example/central/org/short/1.0/short-1.0.jar"),
      { MAVEN_CACHE: r2Short, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      undefined,
    );
    assert.equal(shortRes.status, 502);
    assert.equal(shortRes.headers.get("Cache-Control"), "no-store");
    assert.equal(r2Short.calls.put, 0);

    // Exact Content-Length (declares 100, sends 100) still succeeds and caches
    const r2Exact = createFakeR2();
    const exactBytes = new Uint8Array(100).fill(0x2a);
    const exactHandler = createMirrorHandler({
      maxMavenBytes: 1024,
      maxBufferedCacheBytes: 1024,
      fetchImpl: async () =>
        new Response(streamFromChunks([exactBytes]), {
          status: 200,
          headers: { "Content-Type": "application/java-archive", "Content-Length": "100" },
        }),
    });
    const exactRes = await exactHandler(
      authedRequest("https://mirror.example/central/org/ok/1.0/ok-1.0.jar"),
      { MAVEN_CACHE: r2Exact, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      undefined,
    );
    assert.equal(exactRes.status, 200);
    assert.equal(exactRes.headers.get("Cache-Control"), IMMUTABLE_CACHE_CONTROL);
    assert.deepEqual(new Uint8Array(await exactRes.arrayBuffer()), exactBytes);
    assert.equal(r2Exact.calls.put, 1);
  });

  it("bounds BYPASS streams when upstream sends a lying Content-Length", async () => {
    const handler = createMirrorHandler({
      maxMavenBytes: 1024,
      fetchImpl: async () =>
        new Response(streamFromChunks([new Uint8Array(800), new Uint8Array(800)]), {
          status: 200,
          headers: {
            "Content-Type": "text/plain",
            "Content-Length": "100",
          },
        }),
    });

    // Non-cacheable path (.txt) hits BYPASS path even with bucket present
    const res = await handler(
      authedRequest("https://mirror.example/central/org/bypass/1.0/notes.txt"),
      { MAVEN_CACHE: createFakeR2(), MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(res.status, 200);
    assert.equal(res.headers.get("X-Mirror-Cache"), "BYPASS");
    assert.equal(res.headers.get("Cache-Control"), "no-store");
    await assert.rejects(() => res.arrayBuffer(), /maximum allowed size/);
  });

  it("rejects colon paths with 400 before upstream fetch and serves percent-encoded metadata with short TTL", async () => {
    const r2 = createFakeR2();
    let upstreamCalls = 0;
    const handler = createMirrorHandler({
      fetchImpl: async () => {
        upstreamCalls += 1;
        return new Response("deadbeef", {
          status: 200,
          headers: { "Content-Type": "text/plain", "Content-Length": "8" },
        });
      },
    });

    const colonRes = await handler(
      authedRequest("https://mirror.example/central/https:foo.jar"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(colonRes.status, 400);
    assert.equal(upstreamCalls, 0);
    assert.equal(r2.calls.put, 0);

    const ctx = createFakeCtx();
    const metaRes = await handler(
      authedRequest("https://mirror.example/central/junit/junit/maven-metadata%2exml.sha256"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      ctx,
    );
    assert.equal(metaRes.status, 200);
    assert.equal(metaRes.headers.get("Cache-Control"), METADATA_CACHE_CONTROL);
    assert.notEqual(metaRes.headers.get("Cache-Control"), IMMUTABLE_CACHE_CONTROL);
    assert.equal(await metaRes.text(), "deadbeef");
    await ctx.flush();
    assert.equal(r2.calls.put, 1);
  });
});

describe("mirror Worker core caching & retry behavior", () => {
  it("returns 405 for unsupported HTTP methods", async () => {
    const res = await worker.fetch(
      authedRequest("https://mirror.example/central/foo/bar.jar", { method: "POST" }),
      { MAVEN_CACHE: createFakeR2(), MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(res.status, 405);
    assert.equal(res.headers.get("Allow"), "GET, HEAD");
  });

  it("handles MISS then HIT for immutable jar and streams bytes to client", async () => {
    const r2 = createFakeR2();
    const payload = new Uint8Array([0x50, 0x4b, 0x03, 0x04, 1, 2, 3, 4]);
    let upstreamCalls = 0;

    const handler = createMirrorHandler({
      fetchImpl: async (url) => {
        upstreamCalls += 1;
        assert.equal(url, "https://repo.maven.apache.org/maven2/junit/junit/4.13.2/junit-4.13.2.jar");
        return new Response(payload, {
          status: 200,
          headers: {
            "Content-Type": "application/java-archive",
            "Content-Length": String(payload.byteLength),
            ETag: '"abc123"',
          },
        });
      },
    });

    const ctx1 = createFakeCtx();
    const missRes = await handler(
      authedRequest("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.jar"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      ctx1,
    );
    assert.equal(missRes.status, 200);
    assert.equal(missRes.headers.get("X-Mirror-Cache"), "MISS");
    assert.equal(missRes.headers.get("X-Mirror-Upstream"), "central");
    assert.equal(missRes.headers.get("Cache-Control"), IMMUTABLE_CACHE_CONTROL);
    const missBytes = new Uint8Array(await missRes.arrayBuffer());
    await ctx1.flush();
    assert.deepEqual(missBytes, payload);
    assert.equal(upstreamCalls, 1);
    assert.equal(r2.calls.put, 1);

    // Second request must be served from R2 without hitting upstream.
    const hitRes = await handler(
      authedRequest("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.jar"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(hitRes.status, 200);
    assert.equal(hitRes.headers.get("X-Mirror-Cache"), "HIT");
    assert.equal(hitRes.headers.get("Cache-Control"), IMMUTABLE_CACHE_CONTROL);
    const hitBytes = new Uint8Array(await hitRes.arrayBuffer());
    assert.deepEqual(hitBytes, payload);
    assert.equal(upstreamCalls, 1);

    // HEAD on cached artifact returns HIT with empty body.
    const headHit = await handler(
      authedRequest("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.jar", { method: "HEAD" }),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(headHit.status, 200);
    assert.equal(headHit.headers.get("X-Mirror-Cache"), "HIT");
    assert.equal(headHit.headers.get("Content-Length"), String(payload.byteLength));
    assert.equal(await headHit.text(), "");
    assert.equal(upstreamCalls, 1);
  });

  it("retries upstream 429 and 503 with exponential backoff and Retry-After", async () => {
    const r2 = createFakeR2();
    const sleeps = [];
    let attempt = 0;

    const handler = createMirrorHandler({
      baseDelayMs: 50,
      maxRetries: 3,
      sleepImpl: async (ms) => {
        sleeps.push(ms);
      },
      fetchImpl: async () => {
        attempt += 1;
        if (attempt === 1) {
          return new Response("rate limited", { status: 429, headers: { "Retry-After": "1" } });
        }
        if (attempt === 2) {
          return new Response("temporarily unavailable", { status: 503 });
        }
        return new Response("ok-aar", {
          status: 200,
          headers: { "Content-Type": "application/octet-stream" },
        });
      },
    });

    const ctx = createFakeCtx();
    const res = await handler(
      authedRequest("https://mirror.example/google/androidx/core/core/1.15.0/core-1.15.0.aar"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      ctx,
    );
    assert.equal(res.status, 200);
    assert.equal(res.headers.get("X-Mirror-Cache"), "MISS");
    assert.equal(await res.text(), "ok-aar");
    await ctx.flush();

    assert.equal(attempt, 3);
    assert.deepEqual(sleeps, [1000, 100]); // Retry-After: 1s, then 50 * 2^1 = 100ms
    assert.equal(r2.calls.put, 1);
  });

  it("never caches 404, persistent 429, persistent 503, or HTML 200 error bodies", async () => {
    const cases = [
      { name: "404", status: 404, contentType: "text/plain", body: "not found", maxRetries: 0 },
      { name: "429", status: 429, contentType: "text/plain", body: "too many requests", maxRetries: 1 },
      { name: "503", status: 503, contentType: "text/plain", body: "service down", maxRetries: 1 },
      { name: "html-200", status: 200, contentType: "text/html; charset=utf-8", body: "<html>captcha</html>", maxRetries: 0 },
    ];

    for (const tc of cases) {
      const r2 = createFakeR2();
      const handler = createMirrorHandler({
        maxRetries: tc.maxRetries,
        baseDelayMs: 1,
        sleepImpl: async () => {},
        fetchImpl: async () =>
          new Response(tc.body, {
            status: tc.status,
            headers: { "Content-Type": tc.contentType },
          }),
      });

      const ctx = createFakeCtx();
      const res = await handler(
        authedRequest(`https://mirror.example/central/org/test/${tc.name}/1.0/${tc.name}-1.0.jar`),
        { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
        ctx,
      );
      await res.text();
      await ctx.flush();

      assert.equal(res.status, tc.status, tc.name);
      assert.equal(res.headers.get("X-Mirror-Cache"), "BYPASS", tc.name);
      assert.equal(res.headers.get("Cache-Control"), "no-store", tc.name);
      assert.equal(r2.calls.put, 0, `${tc.name} must not write to R2`);
    }
  });

  it("uses short TTL for maven-metadata.xml and refreshes after expiry", async () => {
    const r2 = createFakeR2();
    let nowMs = 1_700_000_000_000;
    let version = 1;
    let upstreamCalls = 0;

    const handler = createMirrorHandler({
      nowImpl: () => nowMs,
      fetchImpl: async () => {
        upstreamCalls += 1;
        return new Response(`<metadata><versioning><latest>1.${version}</latest></versioning></metadata>`, {
          status: 200,
          headers: { "Content-Type": "application/xml" },
        });
      },
    });

    const url = "https://mirror.example/central/junit/junit/maven-metadata.xml";

    // Initial MISS
    const ctx1 = createFakeCtx();
    const res1 = await handler(authedRequest(url), { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN }, ctx1);
    assert.equal(res1.headers.get("X-Mirror-Cache"), "MISS");
    assert.equal(res1.headers.get("Cache-Control"), METADATA_CACHE_CONTROL);
    assert.match(await res1.text(), /1\.1/);
    await ctx1.flush();
    assert.equal(upstreamCalls, 1);

    // Within TTL -> HIT
    nowMs += (METADATA_TTL_SECONDS - 10) * 1000;
    const res2 = await handler(authedRequest(url), { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN }, createFakeCtx());
    assert.equal(res2.headers.get("X-Mirror-Cache"), "HIT");
    assert.equal(res2.headers.get("Cache-Control"), METADATA_CACHE_CONTROL);
    assert.match(await res2.text(), /1\.1/);
    assert.equal(upstreamCalls, 1);

    // After TTL -> re-fetch MISS
    version = 2;
    nowMs += 20 * 1000;
    const ctx3 = createFakeCtx();
    const res3 = await handler(authedRequest(url), { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN }, ctx3);
    assert.equal(res3.headers.get("X-Mirror-Cache"), "MISS");
    assert.equal(res3.headers.get("Cache-Control"), METADATA_CACHE_CONTROL);
    assert.match(await res3.text(), /1\.2/);
    await ctx3.flush();
    assert.equal(upstreamCalls, 2);
  });

  it("handles cache fill cleanly even without ctx.waitUntil", async () => {
    const r2 = createFakeR2();
    const handler = createMirrorHandler({
      fetchImpl: async () =>
        new Response("pom-xml", {
          status: 200,
          headers: { "Content-Type": "application/xml" },
        }),
    });

    const res = await handler(
      authedRequest("https://mirror.example/central/org/json/json/20240303/json-20240303.pom"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      undefined,
    );
    assert.equal(res.status, 200);
    assert.equal(res.headers.get("X-Mirror-Cache"), "MISS");
    assert.equal(await res.text(), "pom-xml");
    assert.equal(r2.calls.put, 1);
  });

  it("falls back to official GCS Maven Central mirror on 403 from repo.maven.apache.org, but never on 404", async () => {
    const r2 = createFakeR2();
    const visited = [];
    const handler = createMirrorHandler({
      maxRetries: 0,
      fetchImpl: async (url) => {
        visited.push(url);
        if (url.startsWith("https://repo.maven.apache.org/")) {
          if (url.includes("missing")) {
            return new Response("not found", { status: 404 });
          }
          return new Response("blocked", { status: 403 });
        }
        assert.match(url, /^https:\/\/maven-central\.storage-download\.googleapis\.com\/maven2\//);
        return new Response("<project/>", {
          status: 200,
          headers: { "Content-Type": "application/xml", "Content-Length": "10" },
        });
      },
    });

    const ctx = createFakeCtx();
    const okRes = await handler(
      authedRequest("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.pom"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      ctx,
    );
    assert.equal(okRes.status, 200);
    assert.equal(await okRes.text(), "<project/>");
    await ctx.flush();
    assert.equal(r2.calls.put, 1);
    assert.equal(visited.length, 2);

    const notFoundRes = await handler(
      authedRequest("https://mirror.example/central/org/missing/1.0/missing-1.0.pom"),
      { MAVEN_CACHE: r2, MIRROR_AUTH_TOKEN: TEST_TOKEN },
      createFakeCtx(),
    );
    assert.equal(notFoundRes.status, 404);
    assert.equal(visited.length, 3, "404 must not trigger fallback mirror fetch");
  });
});
