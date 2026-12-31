import { describe, it } from "node:test";
import assert from "node:assert/strict";

import worker, {
  UPSTREAMS,
  IMMUTABLE_CACHE_CONTROL,
  METADATA_CACHE_CONTROL,
  METADATA_TTL_SECONDS,
  createMirrorHandler,
  isImmutablePath,
  isMetadataPath,
  parseMirrorRequest,
} from "../src/index.mjs";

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

describe("parseMirrorRequest & artifact classification", () => {
  it("maps all 4 allowlisted prefixes to expected upstream URLs", () => {
    const cases = [
      ["/google/androidx/core/core/1.15.0/core-1.15.0.aar", "https://dl.google.com/dl/android/maven2/androidx/core/core/1.15.0/core-1.15.0.aar", "google"],
      ["/central/junit/junit/4.13.2/junit-4.13.2.jar", "https://repo.maven.apache.org/maven2/junit/junit/4.13.2/junit-4.13.2.jar", "central"],
      ["/gradle-plugins/org/jetbrains/kotlin/android/org.jetbrains.kotlin.android.gradle.plugin/2.0.21/plugin-2.0.21.pom", "https://plugins.gradle.org/m2/org/jetbrains/kotlin/android/org.jetbrains.kotlin.android.gradle.plugin/2.0.21/plugin-2.0.21.pom", "gradle-plugins"],
      ["/distributions/gradle-8.11.1-bin.zip", "https://services.gradle.org/distributions/gradle-8.11.1-bin.zip", "distributions"],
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
});

describe("mirror Worker behavior", () => {
  it("serves /health JSON status for GET and HEAD", async () => {
    const r2 = createFakeR2();
    const res = await worker.fetch(new Request("https://mirror.example/health"), { MAVEN_CACHE: r2 }, createFakeCtx());
    assert.equal(res.status, 200);
    assert.match(res.headers.get("Content-Type") || "", /application\/json/);
    const body = await res.json();
    assert.equal(body.status, "ok");
    assert.equal(body.service, "id-maven-mirror");
    assert.equal(body.r2Bound, true);
    assert.deepEqual(body.upstreams, Object.keys(UPSTREAMS));

    const headRes = await worker.fetch(
      new Request("https://mirror.example/health", { method: "HEAD" }),
      {},
      createFakeCtx(),
    );
    assert.equal(headRes.status, 200);
    assert.equal(await headRes.text(), "");
  });

  it("returns 405 for unsupported HTTP methods", async () => {
    const res = await worker.fetch(
      new Request("https://mirror.example/central/foo/bar.jar", { method: "POST" }),
      { MAVEN_CACHE: createFakeR2() },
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
      new Request("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.jar"),
      { MAVEN_CACHE: r2 },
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
      new Request("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.jar"),
      { MAVEN_CACHE: r2 },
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
      new Request("https://mirror.example/central/junit/junit/4.13.2/junit-4.13.2.jar", { method: "HEAD" }),
      { MAVEN_CACHE: r2 },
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
      new Request("https://mirror.example/google/androidx/core/core/1.15.0/core-1.15.0.aar"),
      { MAVEN_CACHE: r2 },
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
        new Request(`https://mirror.example/central/org/test/${tc.name}/1.0/${tc.name}-1.0.jar`),
        { MAVEN_CACHE: r2 },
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
    const res1 = await handler(new Request(url), { MAVEN_CACHE: r2 }, ctx1);
    assert.equal(res1.headers.get("X-Mirror-Cache"), "MISS");
    assert.equal(res1.headers.get("Cache-Control"), METADATA_CACHE_CONTROL);
    assert.match(await res1.text(), /1\.1/);
    await ctx1.flush();
    assert.equal(upstreamCalls, 1);

    // Within TTL -> HIT
    nowMs += (METADATA_TTL_SECONDS - 10) * 1000;
    const res2 = await handler(new Request(url), { MAVEN_CACHE: r2 }, createFakeCtx());
    assert.equal(res2.headers.get("X-Mirror-Cache"), "HIT");
    assert.equal(res2.headers.get("Cache-Control"), METADATA_CACHE_CONTROL);
    assert.match(await res2.text(), /1\.1/);
    assert.equal(upstreamCalls, 1);

    // After TTL -> re-fetch MISS
    version = 2;
    nowMs += 20 * 1000;
    const ctx3 = createFakeCtx();
    const res3 = await handler(new Request(url), { MAVEN_CACHE: r2 }, ctx3);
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
      new Request("https://mirror.example/central/org/json/json/20240303/json-20240303.pom"),
      { MAVEN_CACHE: r2 },
      undefined,
    );
    assert.equal(res.status, 200);
    assert.equal(res.headers.get("X-Mirror-Cache"), "MISS");
    assert.equal(await res.text(), "pom-xml");
    assert.equal(r2.calls.put, 1);
  });
});
