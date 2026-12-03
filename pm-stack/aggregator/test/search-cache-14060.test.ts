// search-cache-14060.test.ts — #14060 remaining slice (bounded search read).
//
// Oracle: the TTL memoizer's contract, stated as invariants —
//   1. Within the TTL, one computation per key, however many callers.
//   2. Concurrent callers for one key share that single computation.
//   3. After the TTL expires, the next call recomputes.
//   4. A failed computation is never cached; the next call retries.
//   5. The store is bounded: size never exceeds maxEntries, and the
//      oldest entry is the one evicted.
//   6. TTL 0 disables caching entirely (every call computes).
// The clock is injected, so expiry is exact, not slept through.

import { describe, expect, test } from "bun:test";
import { createTtlCache, searchCacheKey, searchCacheTtlMs } from "../src/search-cache.ts";

function harness(ttlMs: number, maxEntries?: number) {
  let now = 1_000_000;
  const cache = createTtlCache<string>({
    ttlMs,
    now: () => now,
    ...(maxEntries === undefined ? {} : { maxEntries }),
  });
  return {
    cache,
    advance(ms: number) {
      now += ms;
    },
  };
}

describe("createTtlCache (#14060)", () => {
  test("within the TTL, compute runs once per key", async () => {
    const { cache, advance } = harness(30_000);
    let calls = 0;
    const compute = async () => `v${++calls}`;
    expect(await cache.get("fleet", compute)).toBe("v1");
    advance(29_999);
    expect(await cache.get("fleet", compute)).toBe("v1");
    expect(calls).toBe(1);
    // A different key computes separately.
    expect(await cache.get("queue", compute)).toBe("v2");
    expect(calls).toBe(2);
  });

  test("concurrent callers share one computation", async () => {
    const { cache } = harness(30_000);
    let calls = 0;
    const compute = async () => {
      calls++;
      await new Promise((r) => setTimeout(r, 10));
      return "shared";
    };
    const [a, b, c] = await Promise.all([
      cache.get("fleet", compute),
      cache.get("fleet", compute),
      cache.get("fleet", compute),
    ]);
    expect([a, b, c]).toEqual(["shared", "shared", "shared"]);
    expect(calls).toBe(1);
  });

  test("after the TTL expires, the next call recomputes", async () => {
    const { cache, advance } = harness(30_000);
    let calls = 0;
    const compute = async () => `v${++calls}`;
    expect(await cache.get("fleet", compute)).toBe("v1");
    advance(30_000);
    expect(await cache.get("fleet", compute)).toBe("v2");
    expect(calls).toBe(2);
  });

  test("failures are never cached", async () => {
    const { cache } = harness(30_000);
    let calls = 0;
    const compute = async () => {
      calls++;
      if (calls === 1) throw new Error("source down");
      return "recovered";
    };
    await expect(cache.get("fleet", compute)).rejects.toThrow("source down");
    expect(await cache.get("fleet", compute)).toBe("recovered");
    expect(calls).toBe(2);
    expect(cache.size()).toBe(1);
  });

  test("the store is bounded and evicts the oldest entry", async () => {
    const { cache } = harness(30_000, 2);
    await cache.get("a", async () => "A");
    await cache.get("b", async () => "B");
    await cache.get("c", async () => "C");
    expect(cache.size()).toBe(2);
    // "a" was evicted: it recomputes. "c" is still fresh: it does not.
    let calls = 0;
    const compute = async () => `x${++calls}`;
    expect(await cache.get("c", compute)).toBe("C");
    expect(calls).toBe(0);
    expect(await cache.get("a", compute)).toBe("x1");
  });

  test("TTL 0 disables caching", async () => {
    const { cache } = harness(0);
    let calls = 0;
    const compute = async () => `v${++calls}`;
    expect(await cache.get("fleet", compute)).toBe("v1");
    expect(await cache.get("fleet", compute)).toBe("v2");
    expect(cache.size()).toBe(0);
  });

  test("clear drops stored values", async () => {
    const { cache } = harness(30_000);
    await cache.get("fleet", async () => "v1");
    cache.clear();
    expect(cache.size()).toBe(0);
    expect(await cache.get("fleet", async () => "v2")).toBe("v2");
  });
});

describe("searchCacheKey / searchCacheTtlMs (#14060)", () => {
  test("keys normalize case and surrounding whitespace", () => {
    expect(searchCacheKey("  Fleet ")).toBe(searchCacheKey("fleet"));
    expect(searchCacheKey("fleet queue")).not.toBe(searchCacheKey("fleet"));
  });

  test("TTL env parsing: default 30s, explicit values, junk falls back", () => {
    expect(searchCacheTtlMs({})).toBe(30_000);
    expect(searchCacheTtlMs({ PM_AGG_SEARCH_CACHE_TTL_MS: "5000" })).toBe(5000);
    expect(searchCacheTtlMs({ PM_AGG_SEARCH_CACHE_TTL_MS: "0" })).toBe(0);
    expect(searchCacheTtlMs({ PM_AGG_SEARCH_CACHE_TTL_MS: "soon" })).toBe(30_000);
    expect(searchCacheTtlMs({ PM_AGG_SEARCH_CACHE_TTL_MS: "-5" })).toBe(30_000);
  });
});
