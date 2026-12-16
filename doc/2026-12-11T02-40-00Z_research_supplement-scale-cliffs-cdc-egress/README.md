# Scaling Cliffs, Incremental View Maintenance, WAL Contention & Verified Blob Egress Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md` — §1.1–1.3 (Quantitative Scaling Cliffs: Graph Query Fan-Out, Journal Validation & Chain-Tip Contention, Blob Replication & TB Egress Economics) and §2 (Four Portable Hosting Shapes, `IDEA-0455` + `IDEA-0021`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced operational mechanics and concrete ID design annotations (`H1`–`H3`).

## 1. Incremental View Maintenance vs. Per-Subscriber Query Fan-Out

Track H §1.1 calculates that re-evaluating a live graph query per subscriber at $U = 1{,}000$ subscribers and $E = 100$ events/s creates $100{,}000$ deliveries/s — saturating 10 CPU cores on a single hot world if uncoalesced.

- **Differential Dataflow** ([`TimelyDataflow/differential-dataflow`](https://github.com/TimelyDataflow/differential-dataflow)) and **[Materialize Views](https://materialize.com/docs/concepts/views/)** formalize incremental view maintenance (IVM): instead of re-scanning base relations on each mutation, a maintained query tracks collection *differences* `(record, time, diff)` and propagates only incremental deltas in $O(|\Delta|)$ work independent of total dataset size.
- **Implication for ID**: Coalescing subscribers into capability equivalence cohorts `(query_ast_hash, capability_cohort_hash)` turns $O(U 	imes E)$ into $O(C 	imes E)$ ($C \ll U$), and maintaining incremental index deltas per cohort keeps Shapes 1–2 (in-process) and Shape 4 (brokered change-feed) on the exact same `ChangeFeedPort` abstraction.

## 2. Single-Writer WAL Contention & Group-Commit Ceilings

Track H §1.1–1.2 compares embedded single-writer stores (`redb` and SQLite WAL) against `1×` (`2,000 commits/s`) and `10×` (`20,000 commits/s`) fleet write rates.

Per the official [SQLite Write-Ahead Logging (WAL) documentation](https://www.sqlite.org/wal.html):

- Readers do not block writers and writers do not block readers, **but only one writer can proceed at a time** (risking `SQLITE_BUSY` under uncoordinated write bursts).
- WAL relies on same-host shared-memory (`-shm`) coordination and therefore **cannot be safely shared across network filesystems (NFS/SMB)**.
- Checkpointing must move frames from the WAL back into the main database file; long-running read transactions pin old WAL snapshots and cause unbounded WAL file growth (and read-latency degradation) until readers release them.

For ID's `FileJournal` and `redb` graph index, two operational lessons follow directly: (1) unbatched per-event `fsync`/`sync_data` caps single-world throughput near ~190–1,100 txn/s, whereas **concurrent waiter group-commit** (coalescing all writers arriving during one `sync_data` into a single durability barrier without accepting an unacked crash-loss window) lifts throughput by an order of magnitude; and (2) long-lived read transactions (e.g., slow cold-join exports) must be bounded or served from immutable snapshots/read replicas so they never stall compaction or bloat WAL/B-tree pages.

## 3. Verified Streaming (`BLAKE3` / `Bao` / `iroh`) & Zero-Egress Object Storage (`R2`, `B2`)

Track H §1.3 identifies raw cloud egress (`$8,423/mo` at `10 TB` stored / `100 TB/mo` egress on AWS S3) as a lethal scaling cliff for community and public hosting.

- **[BLAKE3 specification](https://github.com/BLAKE3-team/BLAKE3-specs/blob/master/blake3.pdf)** and **[Bao verified streaming specification](https://github.com/oconnor663/bao/blob/master/docs/spec.md)**: Because BLAKE3 is natively a Merkle tree over 1 KiB chunks, Bao encodes an inboard or outboard Merkle tree that lets a receiver verify any byte slice incrementally against the 32-byte root hash before downloading the full file.
- **[Iroh documentation](https://www.iroh.computer/docs)**: `iroh-blobs` uses BLAKE3 Bao verified streaming (with 16 KiB chunk groups) so untrusted peers and partial holders can safely serve chunks in parallel — turning a 1,000-peer wake burst from an origin bottleneck into a P2P swarm.
- **Zero-egress / 3×-free object storage**: **[Cloudflare R2 pricing](https://developers.cloudflare.com/r2/pricing/)** charges `$0.00/GB` egress (standard storage `$0.015/GB-mo`), while **[Backblaze B2 pricing](https://www.backblaze.com/cloud-storage/pricing)** includes free egress up to `3×` average monthly stored capacity before `$0.01/GB`. Treating an R2 or B2 bucket as just another untrusted content-addressed Bao provider preserves identical verification semantics across all four Track H portable hosting shapes (`Shape 1` solo → `Shape 4` large central, and `4 → 3 → 1` evacuation).

## 4. Concrete ID Design Annotations (`H1`–`H3`)

- **H1 — Replace naive unacked `Batched` journal mode with waiter-coalesced group commit**: Track H §1.2 notes `JournalAckMode::Batched` currently accepts a 63-event crash-loss window. Switching to waiter-coalesced group commit (hold callers for 1–5 ms or until batch ceiling, flush once, then ack all waiters together) achieves batched throughput with zero acknowledged-event loss.
- **H2 — Cap read-transaction lifetime on embedded stores (`redb` / SQLite WAL) during exports and cold joins**: Serve large graph/journal exports from immutable `ID-PCAP` / `IDBUNDLE/2` snapshots or watermarked read replicas rather than holding a single live `ReadTransaction` open for minutes, preventing WAL bloat and `redb` `6.1×` uncompacted page-growth spikes.
- **H3 — Standardize on BLAKE3 Bao outboard trees for both `iroh-blobs` P2P and R2/B2 HTTP offload**: Storing immutable blobs alongside their Bao outboard proofs lets Shapes 3–4 offload cold/burst reads to zero-egress R2/B2 HTTP range requests while clients run the exact same 16 KiB Bao verification pipeline they use for untrusted P2P swarm peers — eliminating the `BLAKE3` vs. `SHA-256` hash-mismatch friction noted in `federation.md:57`.

## 5. Verified Primary Sources

- Differential Dataflow (`TimelyDataflow/differential-dataflow`): <https://github.com/TimelyDataflow/differential-dataflow>
- Materialize — Views & Incremental Maintenance Concepts: <https://materialize.com/docs/concepts/views/>
- SQLite Write-Ahead Logging (WAL): <https://www.sqlite.org/wal.html>
- BLAKE3 Specification: <https://github.com/BLAKE3-team/BLAKE3-specs/blob/master/blake3.pdf>
- Bao Verified Streaming Specification: <https://github.com/oconnor663/bao/blob/master/docs/spec.md>
- Iroh Documentation: <https://www.iroh.computer/docs>
- Cloudflare R2 Pricing: <https://developers.cloudflare.com/r2/pricing/>
- Backblaze B2 Cloud Storage Pricing: <https://www.backblaze.com/cloud-storage/pricing>
