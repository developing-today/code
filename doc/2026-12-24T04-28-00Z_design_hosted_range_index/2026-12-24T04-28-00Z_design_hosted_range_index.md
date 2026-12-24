# Hosted range index: answer a bridge session's range flights from storage

Issue: #29782

## Intent

A WebSocket bridge session reconciles the hosted store's sync set with a peer's by range: each side sends a flight of ranges, each a key bound and either a fingerprint (the XOR of the first 16 bytes of each id in the range, plus a count), an id list, or a skip. Today the hosted session answers by building a `RangeParty` over the whole sync set: `syncEntries()` reads every `(author, seq, id)` the store holds, sorts them and keeps prefix XORs in memory, once per session (#29605).

That caps how large a hosted tenant can sync:

- **Memory:** about 200 bytes an entry across the key, its encoding and the XOR prefix. A Durable Object has 128 MB, so somewhere under a million events the session cannot start at all, whatever residency the log has.
- **Read cost:** every session reads the whole set first, even when the two sides already agree and the first fingerprint matches. On a D1-resident log (the residency meant for the largest tenants) that is one result set the size of the log, and D1 bounds result sizes too.

The ask from the id direction is cloud scalability; this is the ceiling a large tenant meets first on the sync path. The per-page pull leg (`/v1/bridge/pull`, the native `pull_all`) and the log offsets (#22870) already scale; the range session does not.

## Design

Keep a persistent, incrementally maintained index of the sync set's fingerprints by bucket, and answer flight entries from it, touching only the buckets a range covers.

**Buckets.** A bucket is one author's run of 256 sequence numbers: `(author, seq >> 8)`. Its key range is `[author ‖ seq_lo, author ‖ seq_lo + 256)` in the 72-byte key order (author, big-endian seq, id), so every bucket is a contiguous key range and buckets sort in key order. A row holds the bucket's `count` and its fingerprint as two signed 64-bit integers `fp_a`, `fp_b` (the id's first 16 bytes, big-endian halves).

**Maintenance.** XOR is its own inverse, so adding and removing an id are the same update. SQLite has `&` and `|` on 64-bit integers, and `a XOR b = (a | b) - (a & b)`, so the update is one statement with no read first:

```sql
INSERT INTO bridge_range_buckets (author, bucket, count, fp_a, fp_b) VALUES (?, ?, 1, ?, ?)
ON CONFLICT (author, bucket) DO UPDATE SET
  count = count + excluded.count,
  fp_a = (fp_a | excluded.fp_a) - (fp_a & excluded.fp_a),
  fp_b = (fp_b | excluded.fp_b) - (fp_b & excluded.fp_b)
```

with `count` `+1` or `-1`. It runs in the same transaction as the change to the sync set (the DO's synchronous SQL; the D1 store's existing write batch), so the index never disagrees with the set it summarizes and costs no extra round trip. Membership is by id across the three tables (stored events, every proof header since #29772, waiting events), so the index changes exactly when an id enters the union or leaves it: an append of an id that was waiting moves it between tables and leaves the index alone; a waiting event that expires or is dropped without being stored leaves it. Each store already knows which case it is at those points.

**Answering a flight entry** for the key range `[lo, hi)`:

- `fp`: the buckets wholly inside the range give their count and fingerprint from one aggregate read (XOR across rows is done in the worker; SQLite has no XOR aggregate). The at most two edge buckets that the range cuts are read row by row (at most 256 positions each, plus rivals) from the sync-set tables. If the result matches, skip. If the count is at most T, reply with the ids (read from the tables). Otherwise split.
- **Splitting** is local policy: range.ts says K and T never travel and peers with different values still converge. The index splits a range at bucket boundaries into at most K children, grouping consecutive buckets by cumulative count, with separators that are bucket bounds. A range inside one bucket is answered by building today's `RangeParty` over that bucket's keys alone (at most a few hundred), so the existing, tested code does the work at the leaves.
- `ids`: ranges with ids are small by construction (count at most T on the sender), so they are read from the tables directly.

A session's memory is then the buckets and edge rows the flights touch, not the set. Two sides that already agree finish on the first fingerprint, which is one aggregate over the bucket table.

**D1.** Each flight is answered with a bounded number of queries: one aggregate over the bucket table for all of the flight's full-bucket spans (a `UNION ALL` of per-range sums, as #29765 did for pages), and one read of the edge buckets' rows. Not one per entry.

**Backfill.** Existing stores have no index. A resumable backfill (like the log offset backfill, #22870 slice 1) builds it in bounded steps; until it is complete, sessions use today's whole-set path, so nothing changes for a store mid-backfill. The ready marker and the backfill cursor live in the store's own meta.

**Parity.** The native store (`id-events` `event_store::range`) is the reference for the fingerprint; the index changes how the hosted side computes fingerprints, not what they are. Splitting differently from the native side is allowed by the protocol, and tested.

## Slices

1. Index table and maintenance in the DO store (`bridge-store.ts`), with a check that recomputes every bucket from the tables and compares (used by tests, and by an operator route later). Backfill and ready marker.
2. Indexed range answering in the session (`bridge-session.ts`) for a DO-resident log, behind the ready marker.
3. The same for the D1 store, with per-flight batched reads.
4. Migration snapshot and D1 rehome carry the index, or rebuild it on the target (decide in slice 1; rebuilding avoids a digest change).

## Verified when

- A randomized test drives sessions between an indexed hosted store and today's in-memory `RangeParty` (and the native transcription's simulate loop) over random set pairs, including forks with superseded headers and waiting events, to exact symmetric-difference agreement.
- The bucket check finds every bucket equal to a recomputation after randomized ingest, release, expiry and fork sequences on both stores.
- A session over a 200,000-event store runs without calling `syncEntries()`, and a session where both sides agree reads one aggregate.
- On the D1 store, a flight is answered with a bounded query count independent of its entry count, asserted with the counting fake the D1 tests already use.

---

## 2026-12-24T04-55-00Z Update: slice 1, the index in the DO store

The DO store now keeps `bridge_range_buckets` (count and the fingerprint as four 32-bit words, `fa` to `fd`, rather than two 64-bit halves, so the triggers can parse an id's hex without overflowing a signed integer) and `bridge_range_index_state` (its `ready` row). Stored and waiting events move the index by trigger, the waiting table's `INSERT OR REPLACE` included (a `BEFORE INSERT` trigger takes the replaced row out first). A proof header has no position column in the DO table, so `recordFork` moves the index for a header that is new to the sync set. Neither table is migrated, so a migrated or pre-index store has no `ready` row and is rebuilt by `rebuildRangeIndex()` before slice 2 uses it. `checkRangeIndex()` compares every bucket with a recomputation; `test/range-index.test.ts` drives appends across a bucket boundary, waiting and release, a fork with a superseded header, and expiry. Nothing reads the index yet.

---

## 2026-12-24T05-30-00Z Update: slice 2, DO sessions answer from the index

`IndexedRangeParty` (`src/range-index.ts`) answers range flights from a store's bucket index: per flight it reads the bucket list once, takes the buckets wholly inside a range from their counts and fingerprints, and reads only the keys of buckets a bound cuts. A mismatched range of more than 4,096 keys spanning two or more buckets is split at bucket boundaries into at most K children of about equal count, with the bucket's 40-byte `(author, seq)` prefix as each separator; anything smaller, and every `ids` entry, is answered by a `RangeParty` over that range's keys alone. The session uses it whenever its event store offers `rangeIndex()`, which the DO store does (building the index first if it has none, once); a D1-resident log still answers from `syncEntries` until slice 3.

Deviation: the first session on a store that predates the index builds it from `syncEntries`, so that one session still reads the whole set. Every later session does not. Streaming the rebuild author by author is left for when a store large enough to need it exists.

Verified: `test/range-index.test.ts` reconciles an indexed party against an in-memory one over sets of about 6,000 keys, each side missing a different scatter and holding its own extras, at load limits of 64, 512 and 4,096 and with either side opening, to the exact symmetric difference on both sides; equal sets finish within two flights; a DO store of 700 events answers a whole exchange without calling `syncEntries`. The existing session suites (`bridge-session`, `d1-bridge-session`, `bridge-do`) now run DO sessions through the index and pass.

---

## 2026-12-24T06-05-00Z Update: slice 3, D1 sessions answer from the index

The D1 store keeps the same `bridge_range_buckets` by trigger on all three tables (its proof header table has `author` and `seq`, so headers need no code path). `AsyncIndexedRangeParty` answers a flight by replay: the synchronous party runs over what has been read, every bucket it asked for and lacked is read in one `bucketKeysMany` batch (eight buckets a query), and it runs again until nothing is missing. In the test a flight never took more than three batches.

Deviation: a D1 store is ready only if its schema was set up while it was empty, which covers every new tenant database and every rehome target, and the schema batch clears any stale buckets in the same transaction as it marks one ready. A D1 store that held a sync set before the index existed keeps answering from `syncEntries`. Rebuilding one here is not safe: D1 calls from different requests interleave, so a write landing between the rebuild's read and its write would be missing from an index marked ready. That rebuild needs to run inside the UserDO's serialized write path, and is left as slice 3b. The DO store's rebuild is synchronous, so it has no such gap; its empty-store shortcut now also clears stale buckets.

Verified: a parity test ingests a chain across a bucket boundary, out-of-order arrivals, a fork with a superseded header and an expiring waiting event into both stores, and the D1 index equals both a recomputation and the DO's index; the asynchronous party reconciles to the exact symmetric difference against an in-memory party; a pre-index D1 store returns no index; the D1 session suite now runs through the index and passes.

---

## 2026-12-24T06-40-00Z Update: slice 3b, pre-index D1 stores are rebuilt

A D1 store that held a sync set before the index existed is now rebuilt the first time a session asks for its index. The rebuild runs a run of authors at a time (about 20,000 rows a run, by the sequence tops): one transaction deletes the run's buckets and recomputes them with a single `INSERT … SELECT … GROUP BY author, seq >> 8` over the union of the three tables. SQL has no XOR aggregate, so each 32-bit word's XOR is written bit by bit as `(SUM((w >> b) & 1) % 2) << b`, and an id's words come from its hex with the same expression the triggers use. Because the recomputation is one statement, a write from another request lands either before it (and is counted) or after it (and the triggers apply it), so the gap that made slice 3 defer this does not exist. Two rebuilds at once compute the same buckets. The ready row is written after the last run.

Verified: a parity test corrupts a three-author D1 store's buckets, then rebuilds it through `rangeIndex()` and again one author per run, and both equal a recomputation.

What remains on #29782: slice 4 (migration and rehome carry or rebuild the index; today both rebuild, because neither table is migrated and a rehome target starts empty), and the DO rebuild still lists the sync set once in memory, because the DO's proof header table has no position columns for the SQL form.

---

## 2026-12-24T06-55-00Z Update: slice 4 needs no code

Neither index table is migrated, and both moves already end with an exact index. A D1 rehome target is a fresh database: its schema batch marks the empty store ready, and the import's inserts fill the index by trigger. The rehome test now checks that the target's buckets equal both a recomputation and the source's. A DO migration target receives the sync-set tables without a `ready` row, so its first session rebuilds the index (synchronously, so no write can interleave), as `test/range-index.test.ts` covers for a store filled before its index. The snapshot digest is unchanged because the index is not part of it.

#29782 is done with this. Left for later, only if a store large enough to need it appears: the DO rebuild lists the sync set in memory once, because the DO's proof header table has no position columns for the SQL form slice 3b uses on D1.
