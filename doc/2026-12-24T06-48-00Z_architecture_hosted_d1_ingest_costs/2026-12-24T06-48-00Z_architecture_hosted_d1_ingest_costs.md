# Hosted D1 bridge ingest: the guarded-write pattern and its costs

Lane 8 (id cloud scale and performance), 2026-12-24.

## Intent

A D1-resident tenant's bridge log runs its queries one at a time, so every
sequential query is a round trip the push waits on. Before this work an
accepted event cost four round trips, a released one four, a held one four
plus one per dependency, and every push and log poll first counted every
stored event. This record states the pattern the fixes share, so later work
on the D1 store keeps to it, and lists the cliffs that remain.

## The pattern

1. **Read once, decide, then write once.** The decision probe reads
   everything the decision and the write need in one `UNION ALL` query:
   duplicates, fork proof, the event at the sequence, held rivals, the event
   below, the chain head, whether anything else waits, and up to 40
   dependencies (#29749, #29880).
2. **The write rechecks what the read saw, inside its own transaction.** A
   D1 batch is one transaction. Its first statement inserts into the
   always-empty `bridge_append_guard` table a row that is `1` only if the
   chain still ends where the probe saw it, the author is unforked, and
   (when the probe saw nothing else waiting) nothing else waits. The table's
   `CHECK (ok = 1)` fails otherwise and rolls the batch back; the caller
   then takes the old path, which reads again. The next statement deletes
   the row. This keeps the decision correct under concurrent writers
   without a second read (#29880).
3. **Skip work the guard proved unnecessary.** When nothing else waited, the
   release drain is skipped (#29880). When the first event of an in-order
   run decides to store on an unforked, quiet chain, the rest of the run
   cannot decide anything else and is written 12 events a batch under the
   same guard (#29908).
4. **Counts are kept by triggers, never recounted per request.** The
   UserDO opens a `D1BridgeStore` per request, so an in-memory cache does
   not survive. Kept: stored bytes (#29613), the stored-event count
   (#29927), entries without a log offset (#29940), and the releasable
   held events (#29890). Each is seeded once, only when its table is new.
5. **Bind ids once.** Numbered parameters (`?1 … ?99`) let one id list
   serve several tables under D1's 100-parameter limit (#29915).

### Trigger rules learned on the way

- `INSERT OR REPLACE` fires no delete trigger: a kept value needs a
  `BEFORE INSERT` trigger that takes off the replaced row's share.
- A `BEFORE INSERT` trigger also fires for an `INSERT OR IGNORE` that is then
  ignored, so it must not be used on tables written that way (the log
  offsets). Keep those to `AFTER` triggers.
- A kept value whose table is copied by a migration must not live in a
  copied table: a migration target must start with empty metadata. The
  event count therefore has its own table (#29927).
- Seed statements run on every schema pass: write them as
  `SELECT … WHERE NOT EXISTS (…)` with the count in a scalar subquery, so
  the count runs only when the table is new.
- Without table statistics the planner may scan the wrong table first; a
  `CROSS JOIN` fixes the order where it matters (#29890).

## Costs now

| Step (D1-resident log)             | Round trips                      |
| ---------------------------------- | -------------------------------- |
| Push preflight, up to 99 ids       | 1                                |
| Accepted event                     | 2 (probe, guarded write)         |
| In-order run after its first event | 1 per 12 events                  |
| Held event                         | 3 (probe, state, write) (#29935) |
| Released event in the drain        | 3 (ready seek, probe, write)     |
| Log-offset readiness               | 1 row read                       |

## Cliffs that remain

- A fork records with three reads before its write. Forks are rare.
- The paged export lists the UserDO's blob rows and their content index on
  every page. It is local SQLite and bounded by the blob count.
- The bridge session's HELLO carries every author's head in one frame. Workers
  take WebSocket messages up to 32 MiB, roughly 200,000 authors.
- The front door still reads the tenancy registry fresh for requests with a
  body (#29625), by choice: suspensions take effect on writes at once.

## Verified when

Every D1 parity step checks the D1 store against the Durable Object store,
and that the trigger-kept ready set and unnumbered count equal their
definitions (`test/d1-bridge-ingest-parity.test.ts`). Round-trip tests bound
each step in the table above, and race tests land a writer between the probe
and the write and check the result is still right, failing without the guard.

---

## 2026-12-24T06-52-00Z Update: the export page's blob listing is gone

#29953 removed one of the remaining cliffs listed above: a paged export page
now looks up only the blobs whose recorded BLAKE3 its objects cite, plus the
blobs whose BLAKE3 is not known yet, counted by triggers (the same kept-count
pattern) so later pages skip that lookup once the first page has learned them.
The KV key limit also reads the usage meter's count instead of counting every
key (#29946). The UserDO's own per-request reads (about ten single-row
`meta` reads a request) are local SQLite and were left as they are.

## 2026-12-24T12-20-00Z Update: forks, runs, readiness and reads

- A fork record reads its state in one query, with the run worked out as one past the highest sequence (#29969), so the fork cliff above is gone.
- An in-order run may span many authors: the other authors' chain heads are read in one `VALUES` query, and each author gets its own guard in the write (#29979).
- An ingest batch reads readiness and the expired held ids in one query (#29994).
- A D1 bridge session reads 33 range buckets a query (#30013), and a pull page reads 49 authors a query instead of 12 (#30048). Both bind each value once as a numbered parameter.
- Small writes now route on the front door's cached registry row (#30042), so a busy tenant reads the central registry about once a second, not once per write.

## 2026-12-24T13-20-00Z Update: the live Durable Object store

Production binds neither the tenant D1 store nor tenant Workers, so live tenants run on the UserDO's own SQLite store. That store's reads are in-process, with no round trip to save, so the D1 batching above does not carry over. Batching 25 authors into one `UNION ALL` pull query ran slower than querying each author on its own. Three reads were cut instead:

- A pull page reads kept per-author tops instead of three `MAX(seq)` probes per author, and an author's proof headers through a new `bridge_proof_ids(author)` index (#30213). A full pull over 3,000 forked authors went from 2.1 s to 1.0 s locally. Over 20,000 one-event authors it went from 4.0 s to 3.4 s.
- A range flight reads only the buckets of the author spans it compares, not every bucket (#30223). A near-synced session over 20,000 authors went from 476 to 609 ms down to 322 to 337 ms locally. The opening full-range flight still reads every bucket.
- A batch push that asks for its own heads gets only its own fork reports, and custody checks for an applied chain with one row (#30233).

Measured locally on node:sqlite, the same engine. One accepted event costs about 15 statements, about 0.4 ms in all, and the `bridge_events` insert with its triggers is the largest share. That is roughly 2,500 events a second through one tenant's object. The WebSocket HELLO frame still carries every author's head both ways, and each WebSocket batch ack still lists every fork. Both are protocol shapes, left for a design that changes the protocol.

## 2026-12-24T17-50-00Z Update: WebSocket sessions at scale

- Named authors' heads are read by key (#30248), so a batch push asking for its own heads, or a RESUME, no longer scans every chain. Locally, two named authors over 20,000 chains took 38 ms before and 0.05 ms after.
- A WebSocket session used to rewrite its sync watermark after every message, with every author in it: 83 ms and a 3.3 MB row per message at 20,000 authors. It now rewrites only when the heads changed, using a trigger-kept heads version, and otherwise only refreshes its timestamp (#30570). The watermark is stored one row per author, and a persist writes only the authors that changed (#30594), so the 8 MB row limit, which would have stopped sync at about 48,000 authors, no longer applies.
- The server refused a HELLO or RESUME naming more than 256 heads, so a device holding more authors could not sync over WebSocket at all. The 1 MiB message cap is now the bound, and the peer's announced heads, which nothing read, are no longer stored in the session state (#30580).
- Still open: the server's own HELLO frame lists every author. At about 165 bytes a head it reaches the native client's 16 MiB frame limit near 100,000 authors. Each WebSocket batch ack also still lists every fork.

## 2026-12-25T03-40-00Z Update: in-sync sessions and the batch ack

- The opening range flight of a session that is already in sync is answered from one kept row, the count and XOR fingerprint of the whole bucket table, kept by triggers on the bucket table (#31302). Locally, at 20,000 authors, an in-sync open went from 113 ms to 0.06 ms. A peer that is behind still reads buckets, only for the spans it compares (#30223).
- Each WebSocket batch ack now names only the conflicts of the batch's own authors (#30972), so the last cliff listed in the previous update is gone.

## 2026-12-25T04-10-00Z Update: the kept total on D1, and what it costs

- The D1 store keeps the same whole-index row (#31321), so an in-sync open reads one row instead of every bucket row, and every other flight reads only the buckets of the spans it compares, as the Durable Object store does.
- The kept total costs one more row written for each bucket change, on both stores. A row written is billed at about a thousand rows read, so in billed rows alone the total pays off when each in-sync open saves more than a thousand bucket reads for every event written since the last one. At 20,000 authors one open saves about 20,000 rows read, which covers 20 events between opens; a small tenant gains latency and CPU time, not billed rows. On the Durable Object store an open at 20,000 authors also saves about 110 ms of CPU.
- A pull page now reads the kept author tops 512 at a time and stops once it is full (#31312): a first page at 20,000 authors went from 46 ms to 24 ms locally.

## 2026-12-25T06-20-00Z Update: pulls by author window

- An HTTP pull sent the caller's position for every author on every page, about 90 bytes an author, so a device with more than about 11,000 authors passed the 1 MiB pull body cap and could not pull at all. A pull may now name a window of authors, `from` (inclusive) and `until` (exclusive), and send only that window's positions; a page with more names where the next window starts in `x-bridge-next-from` (#31338). The native `pull_all` sends 4,096 authors' positions a page, about 370 KB, and falls back to every position against a server without windows (#31567).
- On the D1 store a windowed page also reads only its window's author tops, so a page's tops query no longer covers every author.
