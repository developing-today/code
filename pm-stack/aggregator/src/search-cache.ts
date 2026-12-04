// search-cache.ts — #14060 remaining slice: bound the search read.
//
// searchContext re-reads every source (board, roadmap, registry, dns,
// usage, orchestration) and re-runs the full search scan on EVERY query.
// The dashboard's own pattern — the HTML page, its JSON twin, and
// refreshes of both — repeats the same query many times inside a short
// window, so each repeat paid the full scan again (901 KB / 5.6 s warm
// for one common word in the #14060 measurements, before pagination).
//
// This module is the precomputed-projection half of the fix: a small
// in-process TTL memoizer. Within the TTL a repeated key returns the
// already-computed value; concurrent calls for the same key share one
// in-flight computation; failures are never cached; the entry count is
// bounded so the cache itself cannot grow without limit. TTL 0 disables
// caching (every call computes), which is the escape hatch for anyone
// who needs strictly live reads.

export interface TtlCache<V> {
  /** Return the cached value for key, or compute, store, and return it. */
  get(key: string, compute: () => Promise<V>): Promise<V>;
  /** Drop every entry (in-flight computations are unaffected). */
  clear(): void;
  /** Number of stored entries (in-flight computations excluded). */
  size(): number;
}

export interface TtlCacheOptions {
  /** Milliseconds a stored value stays fresh. 0 disables caching. */
  ttlMs: number;
  /** Clock, injectable for tests. Defaults to Date.now. */
  now?: () => number;
  /** Maximum stored entries; oldest entries evict first. Default 64. */
  maxEntries?: number;
}

interface Entry<V> {
  at: number;
  value: V;
}

export function createTtlCache<V>(options: TtlCacheOptions): TtlCache<V> {
  const ttlMs = Math.max(0, Math.floor(options.ttlMs));
  const now = options.now ?? Date.now;
  const maxEntries = Math.max(1, Math.floor(options.maxEntries ?? 64));
  const entries = new Map<string, Entry<V>>();
  const inflight = new Map<string, Promise<V>>();

  async function get(key: string, compute: () => Promise<V>): Promise<V> {
    if (ttlMs > 0) {
      const hit = entries.get(key);
      if (hit && now() - hit.at < ttlMs) {
        // Refresh recency so hot keys survive eviction.
        entries.delete(key);
        entries.set(key, hit);
        return hit.value;
      }
      const pending = inflight.get(key);
      if (pending) return pending;
    }
    const promise = (async () => {
      const value = await compute();
      if (ttlMs > 0) {
        entries.delete(key);
        entries.set(key, { at: now(), value });
        while (entries.size > maxEntries) {
          const oldest = entries.keys().next().value;
          if (oldest === undefined) break;
          entries.delete(oldest);
        }
      }
      return value;
    })();
    if (ttlMs > 0) {
      inflight.set(key, promise);
      // Failures are not cached: evict the in-flight slot on rejection
      // so the next caller retries the computation instead of replaying
      // the failure. The rejection still propagates to every waiter.
      promise.then(
        () => inflight.delete(key),
        () => inflight.delete(key),
      );
    }
    return promise;
  }

  return {
    get,
    clear() {
      entries.clear();
    },
    size() {
      return entries.size;
    },
  };
}

/** The cache key for a raw search query: matching is case-insensitive
 * (searchWork lowercases), so case/whitespace variants share a value. */
export function searchCacheKey(rawQuery: string): string {
  return rawQuery.trim().toLowerCase();
}

/** TTL from the environment: PM_AGG_SEARCH_CACHE_TTL_MS, default 30 s.
 * A non-numeric or negative value falls back to the default; 0 disables. */
export function searchCacheTtlMs(env: Record<string, string | undefined>): number {
  const raw = env.PM_AGG_SEARCH_CACHE_TTL_MS;
  if (raw === undefined) return 30_000;
  const n = Number(raw);
  return Number.isFinite(n) && n >= 0 ? Math.floor(n) : 30_000;
}
