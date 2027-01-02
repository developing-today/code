# Data: store pluralism, graph access patterns, and namespaces

_Track B of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-03 against `main` at `f85a41c42d`. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). Code observations name files under `pkgs/id/` and were read at that revision; nothing here was built or run. Where a statement is an inference rather than a reading, it says so._

> **Status update (2026-12-06 / 2026-12-08, Phase 4):** Foundational Rust graph contracts and `redb` stores landed in Phase 4 (`#18437`): `pkgs/id/crates/id-core/src/graph/blob_object.rs` and `pkgs/id/crates/id-store/src/blob_object_store.rs` (`id.blob/v1` signed blob metadata, encryption/residency/dedup policy, lineage edges, and `ContentStore` bridge; `IDEA-0450`), plus `pkgs/id/crates/id-core/src/graph/journal.rs`, `pkgs/id/crates/id-core/src/graph/journal_batch.rs`, and `pkgs/id/crates/id-store/src/graph_journal_store.rs` (`id.journal/v1` signed genesis/entry/checkpoint records, strict-chain and causal-DAG folding, witness attestations, `O(log N)` skip-link bisection, high-water pins, anti-spam indexing, weak-key `VerifyingKey::is_weak()` admission filtering across all record/envelope paths, and `VartimeMultiscalarMul` batch Ed25519 cold replay with deterministic bisected `verify_strict` fallback and atomic `ingest_entries_batch`; `IDEA-0449`, `IDEA-0558`). Subsequent Track B slices also landed in `pkgs/id/crates/`: per-namespace store profile declarations and immutability checks (`IDEA-0492`, `#18871`) in `pkgs/id/crates/id-core/src/namespace_definition.rs` (`NamespaceDefinition::store_profile`, `KNOWN_STORE_PROFILES = &["indexeddb", "redb", "turso-libsql-http"]`, `check_store_profile`, `NamespaceError::UnknownStoreProfile`) and `pkgs/id/crates/id-store/src/namespace_registry.rs` (`RegistryStateError::StoreProfileChange`); the two-tier `BlobBackend` (`IDEA-0494`, `#22834`) in `pkgs/id/crates/id-store/src/tiered_blobs.rs` (`TieredBlobs`, `ObjectTier`, `WritePolicy::WriteThrough` / `WritePolicy::WriteBack`, `TieredBlobs::flush`); deterministic per-namespace Parquet snapshot export (`IDEA-0495`) in `pkgs/id/crates/id-store/src/namespace_snapshot.rs` (`SnapshotRecord`, `verify_rebuild`); Falcor-shaped path-set graph reads (`IDEA-0498`, `#23395`) in `pkgs/id/crates/id-core/src/graph/path_set.rs` (`GraphPath`, `PathSetRequest::new`, `resolve`, `merge`, `PathOutcome::Failed`, `PathSetResponse::lookups` / `is_stale`, bounded by `MAX_PATHS = 256`, `MAX_HOPS = 16`, `MAX_FAN_OUT = 1024`); cross-namespace shared-blob reachability planning (`IDEA-0499`, `#22834`) in `pkgs/id/crates/id-store/src/shared_blob_reachability.rs` (`ReachabilityLedger`, `SweepPlan::Incomplete`, `MIN_GRACE_SECS = 86_400`, `ReachabilityLedger::holders`, `tier2_key`, `verify_read`, delegating deletion to `pkgs/id/crates/id-store/src/gc.rs`); and the capability-masked `GraphAcceleratorPort` reference (`IDEA-0557`, `#21500`) in `pkgs/id/crates/id-core/src/graph/accelerator.rs` (`GraphAcceleratorPort`, `MaskedMatrix`, `AccelError::StaleMask`). Wiring these stores into `id-worlds` / `id serve` runtime paths, concrete S3/R2 HTTP `ObjectTier` adapters, hub-and-spoke replication contracts, broker-class streaming fan-out (`IDEA-0496`), and the `SuiteSparse:GraphBLAS` FFI backend (`IDEA-0497`) remain follow-up work.
>
> **Status update (2026-12-31, `main` at `88ac4a7d`):** Reconciled the `p2panda-store` note below against [`pkgs/id/Cargo.toml`](../../Cargo.toml) (`default-features = false`, store traits only without SQLite) and re-verified `KNOWN_STORE_PROFILES = &["indexeddb", "redb", "turso-libsql-http"]` in [`pkgs/id/crates/id-core/src/namespace_definition.rs`](../../crates/id-core/src/namespace_definition.rs).

## The answer first

ID is already plural about storage, but the pluralism is per-surface, not declared. Each surface picked a store and hard-wired it: redb behind the native record-store port, libSQL/Turso for the hosted leg, IndexedDB for the browser projection, SQLite (rusqlite) inside `id-store` and `id-events`, Postgres behind the `id-pg` query translation layer. What is missing is the thing Track B exists to name: **a store is a profile of a port, declared per namespace, with the journal as the only store-independent truth.** Three consequences follow.

- **The journal, not any store, is the canonical data.** Every store ID runs in production today is rebuildable from journaled entries plus content-addressed blobs, and the read-only replica already proves a store can be a pure projection of a journal. Store pluralism is therefore safe exactly to the extent that a new store is admitted as a projection/conformance profile, never as a second source of truth.
- **Graph access is a capability boundary, not a store login.** `id-pg` already translates and refuses rather than passing raw SQL through (its `refusal.rs` / `translate.rs` split). That shape — declare the query shape, translate, refuse the rest — generalises to every graph backend, including GraphBLAS-style matrix kernels behind the same boundary.
- **Namespaces are the unit of store choice.** `namespace_registry.rs` already registers namespaces; admission annotations are already namespaced and non-authoritative. A namespace is where a store profile, a retention rule, and a replication shape can be declared once and checked, instead of being re-decided per surface.

What already exists and can carry this:

- **A port contract with capability profiles** (redb / libSQL / IndexedDB) and a shared conformance fixture — the admission test any new store profile must pass.
- **Content-addressed blobs** verified on replay: a journal `BlobStored` entry carries the bytes' hash and replay refuses a mismatch, so blob storage is already store-agnostic.
- **A graph index and note-link projections** computed from the store, not stored as truth.
- **p2panda-store in the workspace dependency graph** (`default-features = false` — store traits only, without its `sqlite` feature; see [`pkgs/id/Cargo.toml`](../../Cargo.toml), which also excludes `vendor/p2panda-sync` from the workspace specifically to keep `p2panda-store/sqlite` and `sqlx` out of `Cargo.lock`).

What is missing:

- A declared store profile per namespace (engine, durability, replication shape), checked at open time.
- A hub-and-spoke replication contract: which store is the hub for a namespace, which are spokes, and what a spoke may write while disconnected.
- Any columnar/analytical leg (Parquet-class) for measurement and export, and any object-storage (S3-class) blob tier behind the content store.
- A streaming leg (NATS/Redpanda-class) evaluated against the envelope outbox ID already has, rather than adopted as a second event system.
- A GraphBLAS-style kernel experiment behind the `id-pg` boundary for the traversal shapes the graph index cannot serve.

## What exists today

### One port, several engines

The record-store port contract is defined in Rust (`id-core`), with capability profiles for redb and libSQL, and the browser's IndexedDB adapter was adopted as a bounded, opt-in projection profile after a conformance evaluation (see [the IndexedDB profile chapter](store.md)): a shared 25-step fixture, executed against each profile, with profile-specific expectations only where outcomes legitimately differ. This is the strongest data-layer asset ID has: **a new store is admissible by passing a fixture, not by argument.** Turso/libSQL has a first-class module in `id-store` (`turso.rs`, `vfs_turso_store.rs`, `recommendation_turso_store.rs`), so the hosted leg is code, not a plan.

### SQLite is already the hub shape

`id-store` and `id-events` both depend on rusqlite with the bundled SQLite. That is the hub-and-spoke pattern already, minus the declaration: SQLite is the embeddable hub every spoke can carry (a single file, zero-config, the same engine on laptop, server and — via the p2panda-store `sqlite` feature noted in the workspace `Cargo.toml` — inside the sync stack). The lesson from the wider ecosystem (Litestream, LiteFS, Turso's embedded replicas) is uniform: SQLite hub-and-spoke works when the write path is single-writer per shard and replication is a log shipment problem, and it fails when two spokes both believe they can write the same rows. ID's journal already enforces the single-writer shape per world; the missing piece is stating it per namespace.

### The journal is graph-native already

The world journal records entries, not table mutations; blobs are content-addressed and hash-verified on replay; a read-only replica restores from the verified journal and refuses local mutation. In the vocabulary of this track: ID does not need a "graph-native journal" adopted from outside — it has one, and the research conclusion is to **protect that property**: any store profile that cannot be rebuilt from journal + blobs is not a profile, it is a fork. (Inference: this rebuild property is demonstrated today for worlds and replicas; extending the same rebuild test to every store profile is the proposed conformance addition, IDEA-0493.)

### Graph query is a translation boundary

`id-pg` is a translation and refusal layer (`translate.rs`, `query.rs`, `refusal.rs`, `mapping.rs`): graph-shaped queries are mapped onto the store, and unmapped shapes are refused rather than executed. SQL/PGQ as a capability boundary is already inventoried (IDEA-0003). The prior-art lesson from graph databases proper (Neo4j, Kuzu, LadybugDB) is that the query language is the lock-in, not the storage: ID's refusal-first boundary is the right defence, and it should stay the only door even if a specialised engine is admitted behind it.

### Namespaces exist as a registry, not yet as a policy

`id-store` has a `namespace_registry.rs`, and the admission pipeline already returns namespaced, non-authoritative annotations that must stay inside the returning hook's own registered namespace. So namespaces already scope _annotation authority_. They do not yet scope _storage_: nothing in the registry says which store profile, retention, or replication shape a namespace lives under. That is the cheapest high-leverage extension this track found (IDEA-0492).

## The candidate stores, one by one

### Redpanda / Kafka-class logs

A durable, partitioned event log with consumer groups. **Steal:** the consumer-group offset model for fan-out readers of the envelope stream — ID's Atlas sweep legs already think in cursors. **Avoid:** adopting a log broker as a second event truth beside the journal. A broker is a transport and fan-out shape (Track E's territory); the moment journal entries are _only_ in the broker, the rebuild property dies. Verdict: evaluate as a hosted fan-out projection of the journal, never as its home (IDEA-0496).

### NATS / JetStream

Subject-based messaging with an embedded, single-binary streaming leg (JetStream) and a KV/object store that is deliberately small. **Steal:** subject namespaces as a naming discipline — NATS subjects are the closest deployed analogue to ID's namespace registry, and their wildcard subscription rules are a worked example of scoped authority. **Avoid:** JetStream KV as a record store; its semantics (per-subject streams, size/age retention) are a cache with delusions. Verdict: the naming discipline is worth more than the software.

### Parquet / columnar

Columnar files plus a table format (Iceberg/Delta-class) give cheap analytical scans and a natural export shape. **Steal:** Parquet as the _export and measurement_ format — the measurement chapters already argue from exported rows, and a columnar snapshot of a namespace is the honest way to let outsiders verify scale claims. **Avoid:** any columnar store in the write path; worlds are row-and-journal shaped. Verdict: a snapshot exporter per namespace, rebuildable from the journal, is a small and safe slice (IDEA-0495).

### S3 / object storage

Content-addressed blobs map onto object storage one-to-one: the hash is the key, the journal entry is the receipt. **Steal:** S3 (and S3-compatible local engines) as the blob tier behind `content_store.rs`, with the hash-verified replay as the integrity check object storage itself does not give you. **Avoid:** objects as the record store — listing and small-object latency make a poor journal. Verdict: the natural second blob tier after local disk, gated on the same conformance fixture as every other profile (IDEA-0494).

### Graph databases and GraphBLAS

Dedicated graph engines (Kuzu/LadybugDB — embeddable, Cypher-speaking) optimise traversal-heavy queries; GraphBLAS reframes traversal as sparse-matrix algebra (BFS as matrix-vector multiply), which is how the largest graph analytics actually run. **Steal:** the GraphBLAS framing for the _measurement_ question — which of ID's graph shapes (note links, backlinks, federation reachability) are traversal-bound and would benefit from a matrix kernel behind the existing boundary. **Avoid:** a second query language exposed to apps; Cypher/GQL at the app surface would fork IDEA-0003's boundary. Verdict: one bounded experiment — the note-link/backlink projection recomputed as a sparse-matrix product, compared against `graph_index.rs` on the measurement harness (IDEA-0497).

### Falcor (and the GraphQL-adjacent lesson)

Netflix's Falcor is not a store; it is a _graph access pattern_: one virtual JSON graph, path-based reads, a router that batches and dedupes behind it, and aggressive normalisation of responses into the client's cache. **Steal:** the path-set request shape for graph reads across hosts — a client asks for paths, the host resolves each against its own stores, and partial failure is per-path, which matches ID's "what a disconnected node can say about the graph" problem exactly. **Avoid:** Falcor itself (unmaintained upstream) and any client-side cache coherence promises stronger than "the journal sequence tells you if you are stale". Verdict: adopt the pattern in the graph-access design, not the library (IDEA-0498).

### Content-addressed blobs beyond worlds

Blobs are content-addressed inside world journals today. The generalisation — every media/document byte in ID addressed by hash, with the graph holding only references — is the pattern IPFS and atproto both validate at scale, and `id-import-atproto` already imports one such corpus. The gap is a _cross-namespace_ blob store with a GC rule tied to journal reachability (`graph_gc.rs` exists for the graph; the blob analogue is the missing half, IDEA-0499).

## Namespaces as the declaration point

Pulling the threads together: store profile, replication shape, retention, blob tier and export format are all properties a namespace can declare once, in the registry that already exists, and every surface then inherits. This is also where Track B hands off: Track C takes graph access and OCAP proper; Track F's curator apps presuppose namespaces that mean something; Track I's backup gap is, in this track's terms, the absence of a per-namespace snapshot contract. The reflection the programme asks for: at 3 months a user wants their namespace to survive a laptop loss (hub replication); at 1 year, to move a namespace between hosts without an export/import ritual (declared profile, portable snapshot); at 2 years, to hand a namespace to a friend or a community (namespace as the transfer unit); at 5 years, to read a 5-year-old namespace with current software (the journal rebuild property is the only promise that survives that long — which is why this chapter defends it first).

## Inventory entries added by this track

IDEA-0492 to IDEA-0499, appended to `idea-inventory.toml`: per-namespace store profiles (0492), the journal-rebuild conformance test for every profile (0493), an S3 blob tier (0494), Parquet namespace snapshots (0495), a journal fan-out projection evaluated against broker-class logs (0496), the GraphBLAS backlink experiment (0497), Falcor-style path-set graph reads (0498), and a cross-namespace content-addressed blob store with reachability GC (0499). Numbering starts at 0492 because Track F landed IDEA-0484–0491; Track I's PR #18822 also claims the 0484 range and renumbers on rebase per the standing protocol — if it lands after this chapter, its entries follow these.

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for guest capability `wants` declarations, ceilings, and provider contracts enforced by the world runtime.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary between compiled world modules and the `id-worlds` host (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm ABI v1 & native stdio platform:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm guest contract (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`-`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
