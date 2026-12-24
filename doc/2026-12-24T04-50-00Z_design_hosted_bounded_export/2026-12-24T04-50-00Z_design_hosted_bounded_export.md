# Bounded hosted export: page the objects, reference the blobs

Issue: #29830

## Intent

Export is how a hosted user takes their data out, and it stays available at the storage cap (#3811). `GET /v1/bridge/export` (`src/export.ts`, `produceExportSets`) answers with every applied signed object and every blob the objects cite, in one JSON body, with byte fields as JSON number arrays (the serde shape of `ExportObject` and `ExportBlob` in `pkgs/id/src/hosted_export.rs`). To resolve citations it fetches every blob the user references from R2, because an object cites content by BLAKE3 and the store addresses blobs by SHA-256.

That does not scale with a tenant:

- The whole export is built in the Durable Object's memory (128 MB) and the number-array form is about four times the bytes. A tenant with a few tens of megabytes of blobs cannot export at all.
- Every export reads every referenced blob's bytes, cited or not, only to compute BLAKE3 for citation matching.
- The answer is one response, so a dropped connection starts again from nothing.

## Design

**Objects page in canonical order.** A new paged form of the export route returns objects in the export's canonical (SHA-256 hash) order, a bounded page at a time, with a cursor (the last hash) and the store's watermark. The client checks that every page carries the same watermark and restarts if the store moved, so the assembled set is one consistent snapshot. `build_export` and `verify_import` are unchanged: the client assembles the pages into the same `objects` list, and the manifest digest is computed over the same concatenated hashes.

Canonical order needs each object's SHA-256. A side table `bridge_export_hashes (sha256 PRIMARY KEY, id)` holds it, filled lazily a page at a time on the first paged export and kept by the ingest path afterwards, so a page is an indexed range scan rather than a hash of the whole log.

**Blobs by reference.** The page lists each object's `blob_refs` (SHA-256), and the client fetches each cited blob once through the existing blob read, streamed, rather than inside the export body. Only cited blobs move.

**Citations without reading every blob.** The blob reference table gains a `blake3` column, computed when a blob is stored and backfilled once for existing rows, so a BLAKE3 citation resolves to its SHA-256 by lookup. A citation no row satisfies still fails the export loudly, naming the hash, as today.

**Compatibility.** The current one-shot route stays for small stores and existing callers. The native client uses the paged form when the server offers it.

## Slices

1. `blake3` on blob references, kept at upload and backfilled, and citation resolution by lookup in the existing export. The one-shot export stops reading uncited blobs.
2. `bridge_export_hashes` and the paged objects route, with watermark consistency.
3. The native client assembles a paged export and fetches cited blobs by reference, then hands the sets to `build_export` unchanged.

## Verified when

- A paged export of a store with forks, waiting events and cited and uncited blobs assembles to exactly the sets the one-shot route returns, and `verify_import` accepts it.
- A store write between two pages makes the client restart, and the restarted export matches the new state.
- Exporting a store whose uncited blobs are large reads none of them, counted with the fake R2 bucket the tests already use.
- A page's memory is bounded by its page size, not the store, checked by exporting a store larger than one page several times over.

---

## 2026-12-24T07-10-00Z Update: slice 1, citations by recorded BLAKE3

Deviation: the BLAKE3 lives in a side table `blob_content (hash, blake3)` in the UserDO rather than a column on `blobs`, and it is learned the first time an export reads a blob rather than at upload. That keeps uploads from hashing twice and leaves the migrated `blobs` table and the migration snapshot digest unchanged; a migration target relearns it on its first export. A frozen or sealed migration source records nothing, so its export stays a read.

`produceExportSets` now finds the content the objects cite first, then reads a blob only if its BLAKE3 is unknown or cited, and keeps the bytes only of cited blobs. A recorded BLAKE3 is checked whenever its blob is read, and a citation that no longer resolves still fails the export loudly. In the test, the first export reads an uncited blob once and the second reads only the two cited blobs, with identical sets and digest.

---

## 2026-12-24T07-40-00Z Update: slice 2, the paged routes

Deviation: pages come in `(author, seq)` order, not hash order, so there is no hash side table. Canonical (hash) order only matters to the manifest digest, which `build_export` computes over the assembled set; the client sorts. Applied events are append-only, so the event watermark (the applied count) names the snapshot: the caller keeps the first page's and starts again if a later page names another.

`GET /v1/bridge/export/objects?after=author:seq&limit=N` returns up to N objects (default 256, at most 1,024, and stopping early past 4 MiB of object bytes), each in the existing wire shape with its cited blobs' SHA-256 in `blob_refs`, plus `next` and `watermarks.events`. No blob bytes are read for a page except to learn a BLAKE3 the store does not know yet (slice 1). `GET /v1/bridge/export/blob/{sha256}` streams one referenced blob from R2 without buffering it. Both sign under the `export` proof context and are exempt from the request cap, like the one-shot export, which stays.

Verified: the paged export at limits 1, 3 and 256 assembles, sorted, to exactly the one-shot export's objects with one watermark throughout, and each cited blob read apart is the one-shot export's blob; bad cursors, limits and hashes are refused; both stores page applied events identically.

Slice 3 (a client that assembles a paged export) is next.
