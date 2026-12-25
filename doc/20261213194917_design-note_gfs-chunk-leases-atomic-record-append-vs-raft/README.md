# GFS Chunk Leases & Atomic Record Append vs Raft Log Segments — Design Note

Design note comparing the Google File System (GFS) consistency machinery —
64 MB chunks, chunk leases, and at-least-once atomic record append — with
modern Raft-replicated log segments, and stating the invariants a
distributed storage system must preserve whichever model it borrows from.
Sources: Ghemawat, Gobioff & Leung, "The Google File System" (SOSP 2003);
Ongaro & Ousterhout, "In Search of an Understandable Consensus Algorithm"
(USENIX ATC 2014).

Filed for developing-today/code#25159 (batch 21513-b122, Track A follow-up;
refs #21513, #18437, #20785). Source supplement:
research-supplement-gfs-sosp2003-chunks-leases-atomic-record-append-21513-b122-v1.

## 1. The two models in one paragraph each

**GFS.** A single master holds metadata; file data lives in fixed-size
64 MB chunks on chunkservers, each chunk replicated (default 3×). The
master grants a **lease** (initially 60 s, extendable by heartbeat) to one
replica — the _primary_ — which picks a total order for all mutations to
that chunk and forwards that order to secondaries. Writes follow a
data-flow / control-flow split: data is pushed along a chain for bandwidth,
then the primary assigns sequence numbers. **Record append** is a separate
operation: the client supplies only data, GFS chooses the offset, appends
atomically **at least once**, and returns the offset. If an append fails or
a replica is short on space, the chunk is **padded** and the client retries;
the result may contain duplicate records and padding regions.

**Raft log segments.** A leader is elected per consensus group for a term;
clients send commands to the leader, which appends them to its log at a
chosen index, replicates them to a majority, and only then **commits**
(applies) them. Commitment is the visibility boundary: an entry is durable
and visible exactly when a majority holds it and the leader has marked the
commit index. There is no padding and no duplicate application — the log
index makes every entry's position unambiguous, and followers truncate
conflicting suffixes on election.

## 2. Invariant comparison

| Property                          | GFS chunk + lease                                                                                                                | Raft log segment                                                                                           |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Mutation ordering authority       | Lease-holding primary per chunk                                                                                                  | Leader per group per term                                                                                  |
| Ordering scope                    | One chunk only; no cross-chunk order                                                                                             | Whole log of the group                                                                                     |
| Write acknowledgement means       | All replicas applied the mutation in the primary's order (or error)                                                              | Entry committed on a majority and applied                                                                  |
| Duplicate writes possible         | Yes — record append retries produce duplicate records by design                                                                  | No — leader assigns each command one log index; retries are deduplicated by the client/session or by index |
| Gaps in the data                  | Yes — padding regions after failed/partial appends                                                                               | No — log is a dense sequence of indices                                                                    |
| Stale reads possible              | Yes — a replica may lag; GFS explicitly permits stale data                                                                       | Linearizable reads available (leader lease / ReadIndex); follower reads are stale by choice, not accident  |
| Failure of ordering authority     | Lease expiry; master re-grants; mutations pause or fail                                                                          | Election timeout; new term; uncommitted suffix may be truncated                                            |
| Consistency promise to the client | "Consistent but possibly undefined" regions after concurrent/failed mutations; defined regions after successful serial mutations | State-machine safety: committed entries never change, never reorder                                        |

## 3. The invariants that actually matter

Whichever model a system borrows, these must hold — they are the testable
core of this note:

1. **Single ordering authority per unit of replication.** At any moment at
   most one node assigns sequence order for a chunk (GFS lease) or a log
   (Raft term + leadership). Two concurrent authorities = divergent order =
   unrecoverable ambiguity. Fencing must be by a monotonic token the
   replicas check: lease version / chunk version number in GFS, term in
   Raft. A stale primary/leader that cannot prove a current token must be
   refused, not merely distrusted.
2. **Acknowledgement never precedes the durability boundary.** GFS ack: all
   replicas report the mutation applied (else the region becomes
   _inconsistent_ and the client is told the write failed). Raft ack: commit
   index advanced past the entry. An ack issued before the boundary is the
   one unforgivable bug in both models.
3. **Retries must be idempotent or detectable.** GFS chose _detectable_:
   record append is at-least-once, so applications embed checksums / unique
   record IDs and filter duplicates and padding on read. Raft chose
   _preventable_: one index per command. A system that retries with neither
   property will corrupt data silently.
4. **Undefined regions must be visible as undefined.** GFS padding and
   failed-mutation regions are detectable (zero-filled padding, checksum
   failure). The failure mode to forbid is a gap or duplicate masquerading
   as valid data.
5. **Authority transfer discards or reconciles the uncommitted tail.**
   Raft truncates conflicting uncommitted entries on election. GFS bumps
   the chunk version number when re-granting a lease after failure, so a
   stale replica's mutations are detectable and it can be excluded from
   reads until it re-syncs. Skipping the version/term bump on transfer is
   how split-brain writes get in.

## 4. Where each model wins

- **Throughput-oriented bulk append** (logs, telemetry, batch ingest):
  GFS-style record append wins. No client-chosen offsets, no coordination
  on position, padding cost is bounded and rare, and consumers of append
  streams usually already tolerate (or want) at-least-once semantics.
- **Metadata, configuration, membership, anything read-modify-write:**
  Raft wins. Dense ordered log, linearizable reads, no undefined regions —
  the cost (majority latency per entry, leader bottleneck per group) is
  paid on small data where correctness dominates.
- **The common production answer is both:** Raft (or equivalent consensus)
  for the metadata/ catalogue plane, GFS-style leased chunks for the data
  plane — which is exactly GFS's own architecture (master state is the
  consensus-critical part; chunk mutation order is per-chunk).

## 5. Invariant test sketch (FoundationDB-style deterministic simulation)

A test harness borrowing this note should, under a deterministic
fault-injection simulator (random node kills, partitions, clock skew,
message delay/duplication):

1. Drive concurrent record appends and ordinary writes against one chunk /
   log segment from N clients, each record carrying a unique ID and a
   checksum.
2. Kill the primary/leader mid-append at randomized points; force lease
   expiry / new elections; partition the old authority and let it keep
   trying to order mutations (fencing probe).
3. Assert after recovery:
   - every acknowledged append's record ID appears at least once in the
     readable region (GFS) / exactly once in the committed log (Raft);
   - no record with a bad checksum is ever returned as valid data;
   - padding/gap regions are reported as padding, never as records;
   - no two replicas disagree on the order of acknowledged mutations;
   - the fenced old authority ordered zero mutations after its token was
     superseded.
4. Run the same seed corpus against both models; the assertions above are
   model-parameterized (at-least-once vs exactly-once) — everything else
   must hold identically.

## 6. Review checklist for this repo's storage work

- [ ] Every replicated unit names its single ordering authority and its
      fencing token (lease version, term, epoch) — and replicas verify it.
- [ ] Write/append acknowledgement is issued only after the stated
      durability boundary, and the boundary is written down next to the code.
- [ ] Retry paths state their duplicate semantics: prevented, or detectable
      via unique IDs + checksums, with the reader-side filter implemented.
- [ ] Failed/partial writes leave detectably-undefined regions, never
      plausible-looking data.
- [ ] Authority transfer bumps the fencing token and reconciles or discards
      the uncommitted tail before new mutations are ordered.
- [ ] Stale-read exposure is an explicit, documented choice per read path,
      not an accident of replica lag.
