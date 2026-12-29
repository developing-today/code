// Range flights answered from the range index (#29782 slice 2).
//
// A `RangeParty` answers a flight from the whole sync set in memory.
// `IndexedRangeParty` answers the same flights from the store's
// bucket index (bridge-store.ts `bridge_range_buckets`): a range's
// count and fingerprint are the XOR of the buckets wholly inside it
// plus the keys of the at most two buckets its bounds cut, read from
// the store. A large mismatched range is split at bucket boundaries
// (K and T are local policy in range.ts, so peers still converge); a
// range small enough to hold is answered by a `RangeParty` over its
// keys alone, so the existing code does the leaves.
//
// Memory per flight is the bucket list and the keys of the ranges
// it loads, not the sync set.

import { RANGE_BUCKET_SHIFT, type RangeBucket } from "./bridge-store.ts";
import { hexToBytes } from "./ed25519.ts";
import { KEY_LEN, keyBytes, type RangeEntry, type RangeParams, RangeParty, type SyncKey } from "./range.ts";

/** What the index reads of a store. */
export interface RangeIndexSource {
  /** Every bucket with entries, in key order. */
  rangeBuckets(): RangeBucket[];
  /** The sync-set keys of one bucket. */
  bucketKeys(author: string, bucket: number): SyncKey[];
  /** The buckets with entries whose author is within `from`..`to`
   * (both inclusive, null for no bound), in key order (#30222). When a
   * source has it, a flight reads only the buckets its compared
   * ranges reach, not every bucket. */
  rangeBucketsWithin?(from: string | null, to: string | null): RangeBucket[];
  /** The count and fingerprint of every bucket together (#31302). When
   * a source keeps it, the whole-range fingerprint costs one read. */
  rangeTotal?(): { count: number; fp: readonly number[] };
}

/** The author a range bound names, padded with zero bytes: every key
 * at or past the bound has an author at or past it, and every key
 * below it an author at or below it. */
function boundAuthor(bound: Uint8Array): string {
  const author = new Uint8Array(32);
  author.set(bound.subarray(0, 32));
  let hex = "";
  for (const b of author) hex += b.toString(16).padStart(2, "0");
  return hex;
}

/** The author spans a flight's compared (non-skip) ranges reach,
 * merged and in order: a bucket outside them touches only skipped
 * ranges. */
export function flightAuthorSpans(msg: readonly RangeEntry[]): { from: string | null; to: string | null }[] {
  const spans: { from: string | null; to: string | null }[] = [];
  let lower: Uint8Array | null = null;
  for (const entry of msg) {
    if (entry.mode.t !== "skip") {
      const from = lower === null ? null : boundAuthor(lower);
      const to = entry.upper === null ? null : boundAuthor(entry.upper);
      const last = spans[spans.length - 1];
      // Bounds increase, so a span only ever joins the one before it.
      if (last !== undefined && (last.to === null || from === null || from <= last.to)) {
        if (last.to !== null && (to === null || to > last.to)) last.to = to;
      } else {
        spans.push({ from, to });
      }
    }
    lower = entry.upper;
  }
  return spans;
}

/** Shape summary of a store's range buckets for diagnostics and telemetry. */
export interface RangeBucketSummary {
  bucketCount: number;
  totalKeys: number;
  uniqueAuthors: number;
  maxBucketCount: number;
  minBucketCount: number;
}

/** Summarize bucket counts and author fan-out in one linear pass. */
export function summarizeRangeBuckets(buckets: readonly RangeBucket[]): RangeBucketSummary {
  if (buckets.length === 0) {
    return {
      bucketCount: 0,
      totalKeys: 0,
      uniqueAuthors: 0,
      maxBucketCount: 0,
      minBucketCount: 0,
    };
  }
  const authors = new Set<string>();
  let totalKeys = 0;
  let maxBucketCount = 0;
  let minBucketCount = Number.POSITIVE_INFINITY;
  for (const b of buckets) {
    authors.add(b.author);
    totalKeys += b.count;
    if (b.count > maxBucketCount) maxBucketCount = b.count;
    if (b.count < minBucketCount) minBucketCount = b.count;
  }
  return {
    bucketCount: buckets.length,
    totalKeys,
    uniqueAuthors: authors.size,
    maxBucketCount,
    minBucketCount,
  };
}

/** A range of at most this many keys is loaded and answered whole. */
export const LOAD_LIMIT = 4096;

const SPAN = 2 ** RANGE_BUCKET_SHIFT;

function prefixFromBytes(authorBytes: Uint8Array, seq: number, fill: number): Uint8Array {
  const out = new Uint8Array(KEY_LEN).fill(fill);
  out.set(authorBytes, 0);
  const hi = Math.floor(seq / 0x100000000);
  const lo = seq >>> 0;
  for (let i = 0; i < 4; i++) {
    out[32 + i] = (hi >>> (24 - 8 * i)) & 0xff;
    out[36 + i] = (lo >>> (24 - 8 * i)) & 0xff;
  }
  return out;
}

/** Per-flight observability snapshot for {@link AsyncIndexedRangeParty.respond}. */
export interface RangeFlightStats {
  readonly passes: number;
  readonly bucketsTotal: number;
  readonly bucketsFetched: number;
  readonly cacheHits: number;
  readonly cacheMisses: number;
}

/** Whether a 72-byte key sorts below a bound, as `RangeParty.idx`
 * compares them: by the bound's length, a key equal to the bound on
 * that length is not below it. */
function below(key: Uint8Array, bound: Uint8Array): boolean {
  const n = Math.min(key.length, bound.length);
  for (let i = 0; i < n; i++) {
    if (key[i] !== bound[i]) return key[i] < bound[i];
  }
  return n < bound.length;
}

interface Unit {
  /** The bucket's lowest key prefix: a split's separator. */
  start: Uint8Array;
  count: number;
  fp: Uint8Array;
  author: string;
  bucket: number;
  /** Set when the range cuts the bucket: its keys inside the range. */
  keys: SyncKey[] | null;
}

function fpBytes(words: readonly number[]): Uint8Array {
  const out = new Uint8Array(16);
  for (let w = 0; w < 4; w++) {
    for (let i = 0; i < 4; i++) out[w * 4 + i] = (words[w] >>> (24 - 8 * i)) & 0xff;
  }
  return out;
}

function xorInto(acc: Uint8Array, add: Uint8Array): void {
  for (let i = 0; i < 16; i++) acc[i] ^= add[i];
}

function keysFp(keys: SyncKey[]): Uint8Array {
  const out = new Uint8Array(16);
  for (const k of keys) xorInto(out, hexToBytes(k.id.slice(0, 32)));
  return out;
}

export class IndexedRangeParty {
  constructor(
    private readonly source: RangeIndexSource,
    private readonly loadLimit = LOAD_LIMIT,
  ) {
    if (!Number.isSafeInteger(loadLimit) || loadLimit < 1) {
      throw new RangeError(`invalid loadLimit: ${String(loadLimit)}`);
    }
  }

  /** The whole key space as one fingerprint range. */
  fullRange(): RangeEntry {
    const total = this.source.rangeTotal?.();
    if (total !== undefined) return { upper: null, mode: { t: "fp", fp: fpBytes(total.fp), count: total.count } };
    const fp = new Uint8Array(16);
    let count = 0;
    for (const b of this.source.rangeBuckets()) {
      xorInto(fp, fpBytes(b.fp));
      count += b.count;
    }
    return { upper: null, mode: { t: "fp", fp, count } };
  }

  /** Answers a flight as `RangeParty.respond` does, from the index.
   * The flight's bounds must already be checked. */
  respond(msg: RangeEntry[], params: RangeParams, learned: Set<string>): RangeEntry[] {
    // #31302: a peer already in sync opens with one fingerprint over
    // the whole key space; the kept total answers it with no bucket read.
    const only = msg.length === 1 ? msg[0] : undefined;
    if (only !== undefined && only.upper === null && only.mode.t === "fp" && this.source.rangeTotal) {
      const total = this.source.rangeTotal();
      const theirs = only.mode;
      const fp = fpBytes(total.fp);
      if (total.count === theirs.count && fp.every((v, i) => v === theirs.fp[i])) {
        return [{ upper: null, mode: { t: "skip" } }];
      }
    }
    const within = this.source.rangeBucketsWithin?.bind(this.source);
    const buckets =
      within === undefined
        ? this.source.rangeBuckets()
        : flightAuthorSpans(msg).flatMap((span) => within(span.from, span.to));
    const out: RangeEntry[] = [];
    const pushSkip = (upper: Uint8Array | null) => {
      const last = out[out.length - 1];
      if (last && last.mode.t === "skip") {
        last.upper = upper;
        return;
      }
      out.push({ upper, mode: { t: "skip" } });
    };
    const pushAll = (entries: RangeEntry[]) => {
      for (const e of entries) {
        if (e.mode.t === "skip") pushSkip(e.upper);
        else out.push(e);
      }
    };
    const authorCache = new Map<string, Uint8Array>();
    const authorBytes = (author: string): Uint8Array => {
      let bytes = authorCache.get(author);
      if (bytes === undefined) {
        bytes = hexToBytes(author);
        authorCache.set(author, bytes);
      }
      return bytes;
    };
    const minKeys = new Array<Uint8Array | undefined>(buckets.length);
    const maxKeys = new Array<Uint8Array | undefined>(buckets.length);
    const minKeyAt = (idx: number): Uint8Array => {
      let k = minKeys[idx];
      if (k === undefined) {
        const b = buckets[idx];
        k = prefixFromBytes(authorBytes(b.author), b.bucket * SPAN, 0);
        minKeys[idx] = k;
      }
      return k;
    };
    const maxKeyAt = (idx: number): Uint8Array => {
      let k = maxKeys[idx];
      if (k === undefined) {
        const b = buckets[idx];
        k = prefixFromBytes(authorBytes(b.author), b.bucket * SPAN + SPAN - 1, 0);
        k.fill(0xff, 40);
        maxKeys[idx] = k;
      }
      return k;
    };
    let lower: Uint8Array | null = null;
    let next = 0;
    for (const entry of msg) {
      const upper = entry.upper;
      if (entry.mode.t === "skip") {
        // A skipped range is answered with a skip: no bucket is read.
        pushSkip(upper);
        lower = upper;
        continue;
      }
      // The buckets this range touches, in key order. Bounds increase,
      // so a bucket wholly below this range is below every later one.
      const units: Unit[] = [];
      while (next < buckets.length && lower !== null && below(maxKeyAt(next), lower)) next += 1;
      let j = next;
      for (; j < buckets.length; j++) {
        const b = buckets[j];
        const min = minKeyAt(j);
        if (upper !== null && !below(min, upper)) break;
        const whole = (lower === null || !below(min, lower)) && (upper === null || below(maxKeyAt(j), upper));
        if (whole) {
          units.push({
            start: min.slice(0, 40),
            count: b.count,
            fp: fpBytes(b.fp),
            author: b.author,
            bucket: b.bucket,
            keys: null,
          });
        } else {
          const keys = this.source.bucketKeys(b.author, b.bucket).filter((k) => {
            const raw = keyBytes(k);
            return (lower === null || !below(raw, lower)) && (upper === null || below(raw, upper));
          });
          if (keys.length > 0) {
            units.push({
              start: min.slice(0, 40),
              count: keys.length,
              fp: keysFp(keys),
              author: b.author,
              bucket: b.bucket,
              keys,
            });
          }
        }
      }
      let count = 0;
      const fp = new Uint8Array(16);
      for (const u of units) {
        count += u.count;
        xorInto(fp, u.fp);
      }
      const loadWhole = () => {
        const keys: SyncKey[] = [];
        for (const u of units) keys.push(...(u.keys ?? this.source.bucketKeys(u.author, u.bucket)));
        // A party over just this range's keys starts at the range's
        // lower bound, so the entry alone is its whole flight.
        pushAll(new RangeParty(keys).respond([entry], params, learned));
      };
      if (entry.mode.t === "ids") {
        loadWhole();
      } else {
        const theirs = entry.mode;
        const equal = count === theirs.count && fp.every((v, i) => v === theirs.fp[i]);
        if (equal) {
          pushSkip(upper);
        } else if (count <= this.loadLimit || units.length < 2) {
          loadWhole();
        } else {
          // Split at bucket boundaries into at most K children of
          // about equal count.
          const parts = Math.min(params.k, units.length);
          let u = 0;
          let seen = 0;
          for (let p = 0; p < parts; p++) {
            const target = Math.floor(((p + 1) * count) / parts);
            const childFp = new Uint8Array(16);
            let childCount = 0;
            // Each child takes at least one unit and leaves one for
            // every child after it.
            do {
              xorInto(childFp, units[u].fp);
              childCount += units[u].count;
              seen += units[u].count;
              u += 1;
            } while (u < units.length - (parts - 1 - p) && seen < target);
            const childUpper = p + 1 < parts ? units[u].start : upper;
            out.push({ upper: childUpper, mode: { t: "fp", fp: childFp, count: childCount } });
          }
        }
      }
      lower = upper;
    }
    return out;
  }
}

/** A store whose reads are asynchronous (the D1 store, #29782 slice 3). */
export interface AsyncRangeIndexSource {
  readonly async: true;
  rangeBuckets(): Promise<RangeBucket[]>;
  /** As `RangeIndexSource.rangeBucketsWithin` (#31321). */
  rangeBucketsWithin?(from: string | null, to: string | null): Promise<RangeBucket[]>;
  /** As `RangeIndexSource.rangeTotal` (#31321). */
  rangeTotal?(): Promise<{ count: number; fp: readonly number[] }>;
  /** Keys of many buckets at once, keyed `author/bucket`. */
  bucketKeysMany(pairs: readonly { author: string; bucket: number }[]): Promise<Map<string, SyncKey[]>>;
}

/** `IndexedRangeParty` over an asynchronous store. A flight is answered
 * by replay: the synchronous party runs over what has been read, every
 * bucket it asked for and lacked is read in one batch, and it runs
 * again, until nothing is missing. The first pass reads the buckets
 * the bounds cut, the second those of ranges small enough to load, so
 * a flight costs a few queries however many entries it has. */
export class AsyncIndexedRangeParty {
  #lastStats: RangeFlightStats | null = null;

  constructor(
    private readonly source: AsyncRangeIndexSource,
    private readonly loadLimit = LOAD_LIMIT,
  ) {
    if (!Number.isSafeInteger(loadLimit) || loadLimit < 1) {
      throw new RangeError(`invalid loadLimit: ${String(loadLimit)}`);
    }
  }

  /** Telemetry snapshot from the most recent completed {@link respond} call. */
  lastFlightStats(): RangeFlightStats | null {
    return this.#lastStats;
  }

  async fullRange(): Promise<RangeEntry> {
    if (this.source.rangeTotal) {
      const total = await this.source.rangeTotal();
      return { upper: null, mode: { t: "fp", fp: fpBytes(total.fp), count: total.count } };
    }
    const buckets = await this.source.rangeBuckets();
    return new IndexedRangeParty({ rangeBuckets: () => buckets, bucketKeys: () => [] }, this.loadLimit).fullRange();
  }

  async respond(msg: RangeEntry[], params: RangeParams, learned: Set<string>): Promise<RangeEntry[]> {
    // #31321: an in-sync open is answered from the kept total, and any
    // other flight reads only the buckets of the spans it compares.
    const only = msg.length === 1 ? msg[0] : undefined;
    if (only !== undefined && only.upper === null && only.mode.t === "fp" && this.source.rangeTotal) {
      const total = await this.source.rangeTotal();
      const theirs = only.mode;
      const fp = fpBytes(total.fp);
      if (total.count === theirs.count && fp.every((v, i) => v === theirs.fp[i])) {
        this.#lastStats = { passes: 0, bucketsTotal: 0, bucketsFetched: 0, cacheHits: 0, cacheMisses: 0 };
        return [{ upper: null, mode: { t: "skip" } }];
      }
    }
    const within = this.source.rangeBucketsWithin?.bind(this.source);
    let buckets: RangeBucket[];
    if (within === undefined) {
      buckets = await this.source.rangeBuckets();
    } else {
      buckets = [];
      for (const span of flightAuthorSpans(msg)) buckets.push(...(await within(span.from, span.to)));
    }
    const cache = new Map<string, SyncKey[]>();
    let bucketsFetched = 0;
    let cacheHits = 0;
    let cacheMisses = 0;
    for (let pass = 0; pass < 8; pass++) {
      const missing = new Map<string, { author: string; bucket: number }>();
      const source: RangeIndexSource = {
        rangeBuckets: () => buckets,
        bucketKeys: (author, bucket) => {
          const cacheKey = `${author}/${bucket}`;
          const keys = cache.get(cacheKey);
          if (keys === undefined) {
            cacheMisses += 1;
            missing.set(cacheKey, { author, bucket });
            return [];
          }
          cacheHits += 1;
          return keys;
        },
      };
      const scratch = new Set<string>();
      const out = new IndexedRangeParty(source, this.loadLimit).respond(msg, params, scratch);
      if (missing.size === 0) {
        for (const id of scratch) learned.add(id);
        this.#lastStats = {
          passes: pass + 1,
          bucketsTotal: buckets.length,
          bucketsFetched,
          cacheHits,
          cacheMisses,
        };
        return out;
      }
      bucketsFetched += missing.size;
      const read = await this.source.bucketKeysMany([...missing.values()]);
      for (const k of missing.keys()) cache.set(k, read.get(k) ?? []);
    }
    throw new Error("the range index replay did not settle");
  }
}
