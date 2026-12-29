# Supplement — Schema Evolution, History Compaction, and Deduplicated Backup Precedents: Cambria, Automerge/Loro, and Restic/Borg

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under the no-compile handoff epic `developing-today/code#20785`)
- **Annotates:** Track I record, §2 "Versioning & Live Graph Schema Migration" and §8 "Whole-World Backup, Restore & Hub Disaster Recovery" — [`doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md`](../2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md); cross-references the unowned retention/shortening gap flagged in `#21513` PR `#21534` (annotations A4 & C2)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified URL (all URLs in §6 verified HTTP 200 on `2026-12-11`); inference and design projections are marked explicitly. This supplement **adds** documentation only: it edits no frozen track record, changes no inventory status, and closes nothing.

## 1. Why this supplement exists

Track I §2 proposes adapting **Project Cambria** bidirectional schema lenses to ID's immutable signed graphs, and Track I §8 designs **`IDBUNDLE/2`** (modeled on IPLD CARv2 + BagIt) for streaming whole-world export/import alongside Litestream/pgBackRest for hub PITR. Together, those two sections leave two critical operational questions under-examined:

1. **How do deployed local-first systems bound unbounded append-only history without breaking sync or schema lenses?** The two first supplements in `#21513` (PR `#21534`, annotations A4 and C2) already flagged that ID lacks a cross-track **retention and history-shortening position**. Modern local-first CRDTs (**Automerge** and **Loro**) hit this exact wall in production and converged on **shallow snapshots** (causal-frontier compaction).
2. **How do recurring whole-node/whole-world backups avoid O(N) storage blowup?** `IDBUNDLE/2` (CARv2 lineage) is an excellent single-shot portable archive, but taking daily or hourly `IDBUNDLE/2` snapshots of a 500 GB community hub without **content-defined chunking (CDC)** deduplication (as in **Restic** and **BorgBackup**) explodes backup storage and I/O.

This supplement examines Cambria, Automerge/Loro shallow snapshots, and Restic/Borg CDC repositories in production, and records three annotations (I1–I3) on Track I.

## 2. Extracted useful ideas, history, and purpose

### 2.1 Project Cambria (Ink & Switch, 2020)

**History and purpose.** Ink & Switch created Cambria (S1, S2) to solve local-first schema evolution where decentralized peers run different app versions concurrently and cannot coordinate a central database migration. Rather than mutating stored documents in place, Cambria translates _edit patches_ on the fly through a graph of declarative bidirectional lenses (`rename`, `add`, `remove`, `hoist`, `plunge`, `wrap`/`head`, `convert`) (S1, S2).

**Key lesson for ID:** Cambria's lens graph composes _adjacent_ version hops (`v1 <-> v2 <-> v3`) so an ecosystem of N schema versions needs O(N) lenses instead of O(N²) pairwise converters — and because lenses translate deltas against an explicit `base` document, unknown fields from `v2` survive a round-trip through a `v1` editor intact (S1, S2).

### 2.2 Automerge & Loro Shallow Snapshots (History Compaction)

**History and purpose.** Local-first CRDT engines like **Automerge** (S3, S4) and **Loro** (S5, S6) originally retained the full operation history of every document to enable arbitrary offline merging and time-travel debugging. In long-lived collaborative documents (millions of keystrokes or graph edits), unbounded history caused multi-second load times and tens of megabytes of metadata overhead for tiny visible state.

**Loro's Shallow Snapshot mechanism (S6):**

- A **shallow snapshot** truncates operation history prior to a chosen **causal frontier** (`Frontiers` / version vector), storing the materialized document state at that frontier while retaining full fine-grained operations _after_ the frontier (S6).
- Peers that have already synced past the shallow frontier continue merging new edits seamlessly; a peer whose last-synced state is _older_ than the shallow frontier detects the frontier mismatch cleanly and performs a state-sync / rebase against the shallow snapshot rather than silently diverging (S6).
- **Direct bridge to `#21513` annotations A4 & C2:** Shallow snapshots provide the exact data-structure primitive missing between Track B §5's append-only journals, Track C §3's Willow prefix-pruning, and Track I §2/§8's long-lived worlds — separating _archival cold history_ (kept in cold `IDBUNDLE/2` / S3 Parquet if desired) from _hot active state_ (compacted at a signed causal-cut checkpoint!).

### 2.3 Restic & BorgBackup (Content-Defined Chunking & Deduplicated Snapshots)

**History and purpose.** **Restic** (S7, S8) and **BorgBackup** (S9) are the gold-standard open-source encrypted backup engines for recurring snapshots over untrusted object storage (S3/R2) or remote SSH targets.

**Core mechanisms:**

- **Content-Defined Chunking (CDC):** Both Restic (Rabin fingerprinting, S7) and Borg (Buzhash rolling hash, S9) slice files and streams at content-derived boundaries rather than fixed offsets. Inserting 100 bytes near the start of a multi-GB journal or SQLite export shifts only the affected chunk(s), preserving >95% deduplication across consecutive snapshots (S7, S9).
- **Encrypted Packfiles & Content-Addressed Tree Snapshots:** Small chunks are aggregated into larger immutable **packfiles** (reducing S3/R2 PUT/LIST API costs by orders of magnitude) referenced by signed/authenticated snapshot trees (S7, S9).
- **Separation of Backup (Append-Only) from Prune (Garbage Collection):** Backup clients only append new packs and snapshot manifests (enabling append-only object-store credentials that resist ransomware!), while `prune` runs separately under an exclusive lock to reclaim unreferenced chunks (S7, S8).

## 3. Mistakes, failure modes, and operational limits

1. **Cambria Lens Composition & Semantic-Invariant Failures:** Even when individual lenses are invertible, composing multiple lenses across 5+ versions can produce subtle default-value drift or violate cross-field invariants (e.g., two fields that must sum to a constant) (S1). Furthermore, Cambria was designed for JSON trees, not cryptographically signed causal DAGs — a backward-projected `v1` write cannot forge a `v2` signature over fields `v1` never saw.
2. **Shallow Snapshot Cutoff Too Aggressive Strands Offline Peers:** If a hub compacts history at a shallow frontier aggressively (e.g., discarding ops older than 24 hours), a legitimate local-first peer returning from a 2-week offline trip cannot merge its local edits against the missing causal ancestor without an explicit **stale-peer rebase / conflict-branch** workflow (S6).
3. **Restic / Borg Prune-Lock & Chunk-Index RAM Cliffs:**
   - **Prune vs. Concurrent Backup Races:** In Restic (S7, S8), `prune` requires an exclusive repository lock; if an exclusive lock is broken carelessly or object-storage eventual consistency lags, `prune` can delete a packfile referenced by an in-flight backup.
   - **Chunk-Index Memory Scaling:** Borg's local chunk index (S9) grows proportionally to the total number of unique chunks in the repository; at multi-TB scale with small average chunk sizes, index RAM and rebuild time become the primary bottleneck during disaster recovery.
4. **Unverified `IDBUNDLE/2` Single-File Backups Don't Deduplicate Across Cadences:** Writing a fresh standalone CARv2-style `IDBUNDLE/2` file (S10) every hour for a 50 GB world consumes 1.2 TB/day unless the recurring snapshot layer stores `IDBUNDLE/2` blocks inside a CDC-deduplicated pack repository and emits standalone `.idb2` / BagIt (S11) archives on demand for export/portability.

## 4. Potential use and concrete consequences for the ID stack

1. **Introduce Signed Causal-Cut Shallow Snapshots (`JournalCheckpointCut`) for ID Worlds:** Combine Loro's shallow-snapshot model (S6) with Track B §5's signed journals: a world owner/hub periodically signs a `JournalCheckpointCut` at a causal frontier `F` (recording `frontier_heads`, `state_blake3`, `schema_hash`, and `retained_cold_archive_ref`). Hot peers sync from `F` forward; cold history `< F` moves to archival storage (or is erased under explicit retention policy, resolving `#21513` A4/C2!). Offline peers reconnecting from `< F` receive a clean `FrontierCompacted` response directing them to rebase their local branch onto `F` rather than failing opaquely.
2. **Enforce a Strict Offline Grace Window Before Compaction:** Never advance the hot compaction frontier past `now - offline_grace_window` (e.g., 30 days for personal/friend worlds, matching `GC_GRACE_MS = 30d` in Track I §8.3) unless the owner explicitly triggers an erasure/GDPR prune.
3. **Layer `IDBUNDLE/2` Over CDC Packfiles for Recurring `id backup` (`IDEA-0185`):** Keep `IDBUNDLE/2` (CARv2 + optional BagIt, S10, S11) as the **portable interchange format** for `id world export/import`, while backing recurring scheduled `id host snapshots` and `id backup` with **content-defined chunked packfiles** (Restic/Borg pattern, S7, S9) over S3/R2 or local disk, using append-only credentials for routine backups and a separate locked `id backup prune` maintenance step.
4. **Bound Lens Chains & Require Golden Round-Trip Fixtures:** For Cambria-style schema lenses (Track I §2.2), cap direct lens-chain hop length (e.g., materialize a direct `v1 -> vN` shortcut lens when chain depth exceeds 4 `[Speculation]`) and require golden round-trip property tests for every registered `lens_hash` before a hub accepts it.

## 5. Annotations on Track I

- **I1 — Track I §2.2 does not address interaction between Cambria lenses and history compaction / shallow snapshots.** As long-lived worlds accumulate schema versions `v1..vN`, retaining infinite raw `v1` ops for lazy on-read lensing collides with storage/load budgets. Pairing Cambria lenses with signed shallow-snapshot frontiers (Loro pattern, S6) lets hot worlds compact older schema generations cleanly while keeping frozen lenses for cold `IDBUNDLE/2` archives.
- **I2 — Track I §8.2 designs `IDBUNDLE/2` as a standalone streaming archive without a deduplicated recurring-snapshot layer.** For `id host snapshots --every` and multi-TB `id backup` (`IDEA-0185`), emitting independent full `.idb2` files per schedule tick causes linear storage blowup; Track I §8.2 should explicitly separate **portable interchange (`IDBUNDLE/2` / BagIt)** from **recurring deduplicated storage (CDC packfiles + append-only backup / locked prune, Restic/Borg lineage)**.
- **I3 — Track I §8.3 omits the cross-track retention/shortening contract flagged in `#21513` PR `#21534` (A4 & C2).** Track I §8.3 already notes `GC_GRACE_MS = 30d` for blob GC, which is the natural anchor for a unified **World Retention & Shallow-Compaction Policy** governing journals (Track B §5), Willow prefix pruning (Track C §3), and backup pruning (Track I §8) together.

## 6. Sources (all live-verified HTTP 200 on `2026-12-11`)

- S1 — Ink & Switch, _Project Cambria: Translate Your Data with Lenses_ (bidirectional schema lens graph, `base` preservation, limits): https://www.inkandswitch.com/cambria/
- S2 — Ink & Switch Cambria repository (`inkandswitch/cambria-project`): https://github.com/inkandswitch/cambria-project
- S3 — Automerge project site (local-first CRDT history & storage): https://automerge.org/
- S4 — Automerge repository (`automerge/automerge`): https://github.com/automerge/automerge
- S5 — Loro CRDT project site: https://loro.dev/
- S6 — Loro Documentation, _Shallow Snapshot_ (causal-frontier history compaction and peer sync semantics): https://loro.dev/docs/advanced/shallow_snapshot
- S7 — Restic Documentation, _Design & References_ (Rabin CDC chunking, encrypted packfiles, append-only snapshots, prune locking): https://restic.readthedocs.io/en/stable/100_references.html
- S8 — Restic repository (`restic/restic`): https://github.com/restic/restic
- S9 — BorgBackup Documentation, _Data Structures & Internals_ (Buzhash CDC, chunk index, deduplicated repository design): https://borgbackup.readthedocs.io/en/stable/internals/data-structures.html
- S10 — IPLD CARv2 Specification (streaming content-addressed archive header + trailing offset index): https://ipld.io/specs/transport/car/carv2/
- S11 — IETF RFC 8493, _The BagIt File Packaging Format (V1.0)_ (fixity manifests for archival interchange): https://www.rfc-editor.org/rfc/rfc8493.txt
- Internal — Track I record §2 & §8 (annotated text, frozen 2026-12-02): [`../2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md`](../2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md); `#21513` PR `#21534` companion supplements [`../2026-12-09T17-31-00Z_research_supplement-journal-append-only-precedents/README.md`](../2026-12-09T17-31-00Z_research_supplement-journal-append-only-precedents/README.md) (A4) and [`../2026-12-09T17-31-00Z_research_supplement-earthstar-to-willow/README.md`](../2026-12-09T17-31-00Z_research_supplement-earthstar-to-willow/README.md) (C2).
