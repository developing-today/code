/**
 * The Worker hot list (#34352): the most frequent queries'
 * embeddings, cached in the Worker isolate itself — tier (b) of
 * the two-tier query-embedding cache, in front of the in-shard
 * tier (a) the search service serves.
 *
 * A hot query's embedding travels WITH the search request to the
 * query's Durable Object, which stores it in its entry (exactly
 * as if it had embedded the query itself) and skips the service
 * embed call entirely: a hot query costs no shard lookup and no
 * embed round-trip. The DO reports where each fill's embedding
 * came from (`meta.embed_source`), and `executeSearch` feeds
 * that back here: only a DO fill that actually embedded (source
 * "service") or read the shard tier (source "stored") counts as
 * a sighting — a fill the hot list itself supplied must not
 * inflate its own frequency.
 *
 * Admission and eviction, deliberately simple:
 *
 *   - key: sha256 hex of (model id, model revision, normalized
 *     query) — the embedding is a pure function of that triple,
 *     so an entry can never serve a different query or space;
 *   - admit after ADMIT_AFTER sightings (3): a query seen once or
 *     twice is not hot, and one-hit wonders never take a slot;
 *   - capacity CAPACITY entries (256); a full list evicts the
 *     least-frequently-used entry (ties: least recently admitted)
 *     — LFU, matching the frequency-based admission;
 *   - sightings live in a bounded side table (SIGHTING_CAPACITY
 *     keys, FIFO-dropped) so the counters themselves cannot grow
 *     without bound either;
 *   - per-isolate and best-effort: a cold isolate starts empty
 *     and re-learns. Nothing here is authoritative — a miss just
 *     falls through to the DO's normal embed path, and the vector
 *     is validated against the pinned space before it is stored
 *     or sent, exactly like a service embed response.
 */
import { EMBED_DIMS, EMBED_MODEL, MODEL_REV } from "./space";
import { normalizeQuery } from "./key";

/** Sightings required before a query's embedding is admitted. */
export const HOT_LIST_ADMIT_AFTER = 3;
/** Maximum embeddings held at once. */
export const HOT_LIST_CAPACITY = 256;
/** Maximum distinct query keys tracked for sightings. */
export const HOT_LIST_SIGHTING_CAPACITY = 4096;

interface HotEntry {
  vector: number[];
  /** DO fills served by this entry's sightings (its frequency). */
  uses: number;
  /** Admission order, for LFU tie-breaks. */
  admittedSeq: number;
}

const sightings = new Map<string, number>();
const entries = new Map<string, HotEntry>();
let admitSeq = 0;

/** The hot-list key for a query: sha256 over the space identity
 * and the normalized text, length-prefixed like the service's
 * cache key so no split can alias a different triple. */
export async function hotListKey(query: string): Promise<string> {
  const normalized = normalizeQuery(query);
  const material = `${EMBED_MODEL.length}:${EMBED_MODEL}|${MODEL_REV.length}:${MODEL_REV}|${normalized}`;
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(material));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function validVector(v: unknown): v is number[] {
  return (
    Array.isArray(v) &&
    v.length === EMBED_DIMS &&
    v.every((x) => typeof x === "number" && Number.isFinite(x))
  );
}

/** The hot embedding for `query`, or undefined when not admitted. */
export async function hotEmbedding(query: string): Promise<number[] | undefined> {
  const entry = entries.get(await hotListKey(query));
  return entry ? entry.vector : undefined;
}

/**
 * Record one DO fill's embedding provenance for `query`.
 * `source` is the DO's `meta.embed_source`:
 *   - "service" / "stored": the fill embedded or read the shard
 *     tier — a genuine sighting; count it, and admit the vector
 *     once the query crosses the threshold;
 *   - "hot-list": the fill used this list's own vector — not a
 *     sighting (it would be self-confirming), but the entry's use
 *     count rises, which is what LFU eviction reads.
 * Anything malformed is ignored: the list is an optimization,
 * never a failure mode.
 */
export async function noteEmbeddingOutcome(
  query: string,
  source: unknown,
  vector: unknown,
): Promise<void> {
  if (source !== "service" && source !== "stored" && source !== "hot-list") return;
  const key = await hotListKey(query);
  const existing = entries.get(key);
  if (source === "hot-list") {
    if (existing) existing.uses += 1;
    return;
  }
  if (existing) {
    existing.uses += 1;
    return;
  }
  const seen = (sightings.get(key) ?? 0) + 1;
  if (sightings.size >= HOT_LIST_SIGHTING_CAPACITY && !sightings.has(key)) {
    // FIFO-drop the oldest sighting counter: bounded memory for
    // the counters, at the price of forgetting cold queries —
    // which is the point.
    const oldest = sightings.keys().next().value;
    if (oldest !== undefined) sightings.delete(oldest);
  }
  sightings.set(key, seen);
  if (seen < HOT_LIST_ADMIT_AFTER) return;
  if (!validVector(vector)) return;
  if (entries.size >= HOT_LIST_CAPACITY) {
    // Evict the least-frequently-used entry; ties go to the
    // least recently admitted.
    let victim: string | undefined;
    let victimUses = Infinity;
    let victimSeq = Infinity;
    for (const [k, e] of entries) {
      if (e.uses < victimUses || (e.uses === victimUses && e.admittedSeq < victimSeq)) {
        victim = k;
        victimUses = e.uses;
        victimSeq = e.admittedSeq;
      }
    }
    if (victim !== undefined) entries.delete(victim);
  }
  entries.set(key, { vector: vector.slice(), uses: seen, admittedSeq: admitSeq++ });
  sightings.delete(key);
}

/** Test/observability surface: sizes and one entry's use count. */
export function hotListStats(): { entries: number; sightings: number } {
  return { entries: entries.size, sightings: sightings.size };
}

export async function hotListUses(query: string): Promise<number | undefined> {
  return entries.get(await hotListKey(query))?.uses;
}

/** Reset the list (tests; a fresh isolate starts empty anyway). */
export function resetHotList(): void {
  sightings.clear();
  entries.clear();
  admitSeq = 0;
}
