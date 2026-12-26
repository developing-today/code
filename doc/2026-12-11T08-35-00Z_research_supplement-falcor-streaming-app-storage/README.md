# Supplement — Netflix Falcor JSON Graph, Streaming/Analytic Stores (NATS JetStream, Redpanda, Parquet/Iceberg), and Operator-Chosen App Storage Abstraction

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track B record, §1, §3, §6 (`IDEA-0014`, `IDEA-0015` / `#7612`, `IDEA-0445`) — [`doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md)
- **Cells covered:** `B7`–`B9` (batch `21513-b8`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification URL (all URLs in §7 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track B makes three load-bearing data-layer bets: (1) store pluralism behind separate ports (§1, `IDEA-0014`) spanning SQLite, NATS JetStream, Redpanda, and Parquet/S3; (2) a clean-room Rust adaptation of Netflix Falcor's JSON Graph path-set fetching (§3, `IDEA-0445` / `#7612`); and (3) `id.storage-needs/v1` (§6), where apps declare semantic storage needs with zero paths or backend names so operators bind backends per hosting shape.

A term census of the frozen Track B record (`2026-12-11`) reveals three concrete operational omissions: `backpressure` appears **0** times, `schema evolution` appears **0** times, and `id.storage-needs/v1` appears only **1** time (its initial declaration, with no failure-mode or capability-denial behavior specified). This supplement grounds those three bets against deployed upstream specifications.

## 2. Netflix Falcor JSON Graph — path-set fetching and sentinel semantics

### History and purpose

Netflix designed **Falcor** (open-sourced 2015) so heterogeneous UI clients could fetch deeply nested, deduplicated domain data from a single virtual JSON model using batched **path sets** (`["worlds", {from: 0, to: 19}, ["title", "owner"]]`) without N+1 REST round-trips or GraphQL's server-side query-planning complexity (source S1).

### Mechanism and learnings for ID

- **Normalized references (`$type: "ref"`) prevent duplicate wire payloads.** Every entity lives once by canonical ID (`worldsById[id]`), and collections hold lightweight `$ref` pointers. This maps cleanly onto ID's graph node IDs and avoids duplicating shared metadata across views.
- **Explicit `$type: "atom"` and `$type: "error"` sentinels enable partial-result caching.** Falcor distinguishes a missing path, a boxed primitive with expiry metadata (`$expires`), and a per-path error sentinel without aborting the entire batch request (source S1).
- **Direct win for `#7612` (`IDEA-0015`):** ID's path-set contract should adopt `$expires` / revision-stamp metadata on atoms so clients know which cached leaves are invalidated by live graph deltas.

### Mistakes and failure modes

- **Silent capability/permission leaks through error sentinels.** In Falcor, returning `$type: "error"` vs. omitting a key leaks whether an object exists. Under ID's zero-leak capability invariant (Track C §2.2), an unauthorized path MUST be indistinguishable from a nonexistent path (`atom(null)` or absent leaf), never an explicit `permission_denied` sentinel unless the caller already holds a discovery capability for the parent container.
- **Unbounded range expansion (`{from: 0, to: 100000}`).** Falcor path sets allow arbitrary integer ranges that can trigger memory spikes in naive routers. ID's path-set grammar must enforce hard per-request fan-out and range-width caps at the admission boundary.

## 3. Streaming and analytic stores — NATS JetStream, Redpanda, SQLite WAL, and Parquet/Iceberg

### History and purpose

- **SQLite WAL mode** (source S2) provides concurrent readers alongside a single writer in an embedded zero-daemon file, making it the default store for local-first hosting shapes.
- **NATS JetStream** (source S3) adds persistent, replicated, subject-filtered streams with pull/push consumers and explicit acknowledgement (`AckExplicit`, `MaxAckPending`) to NATS.
- **Redpanda** (source S4) implements a Kafka-API-compatible, thread-per-core C++ streaming engine without JVM or ZooKeeper overhead, suited to high-throughput event ingestion and tiered object-storage offloading.
- **Apache Parquet** (source S5) and **Apache Iceberg** (source S6) provide columnar, compressed cold-storage files plus ACID snapshot metadata, hidden partitioning, and safe column-ID-based schema evolution on S3-compatible object storage.

### Learnings and failure modes

- **Backpressure is a first-class protocol requirement (not an implementation detail).** NATS JetStream's **pull consumers** with bounded `MaxAckPending` prevent fast producers from OOM-ing slow downstream indexers (source S3), whereas push consumers without flow control drop messages or stall the broker. Track B §1 lists JetStream and Redpanda without specifying backpressure policy (`backpressure` = 0 occurrences). ID's store-port contract for streaming backends must mandate pull-based or credit-based consumption with explicit lag metrics and dead-letter/catch-up semantics.
- **SQLite WAL checkpoint starvation.** Under sustained concurrent read transactions, SQLite's WAL file grows unboundedly because readers pin old frames and block `PASSIVE` checkpoints (source S2). Local-first ID hubs running long-lived read queries must bound read-transaction lifetimes and schedule `TRUNCATE` checkpoints during quiet windows.
- **Parquet small-file explosion and schema evolution.** Writing frequent small Parquet files directly to S3 destroys scan performance and inflates object-store API costs; and renaming/reordering columns without stable field IDs breaks historical reads. Apache Iceberg solves both via immutable manifest lists, background compaction, and numeric field-ID schema evolution (source S6). Track B §1's cold-archive tier should specify a minimum compaction threshold (e.g., target 64–128 MiB row groups) and Iceberg-style numeric field IDs so archived journals remain readable across app versions.

## 4. Operator-chosen storage abstraction (`id.storage-needs/v1`)

### Learnings and failure modes

Track B §6 proposes that apps declare semantic needs (`durability`, `query_pattern`, `retention`, `max_bytes`) in `app.toml` via `id.storage-needs/v1`, leaving operators free to bind SQLite on a laptop or Postgres/Redpanda/S3 on a community hub. The deployed risk — seen across Kubernetes `StorageClass` and cloud-function bindings — is **semantic impedance mismatch**:

- An app declaring `ordering: causal` and `durability: local_fsync` behaves very differently when bound to an eventually consistent object store vs. SQLite WAL.
- `id.storage-needs/v1` therefore needs an explicit **capability-downgrade / binding-refusal contract**: if an operator's available backend cannot satisfy a required durability or consistency class, binding must fail closed at pre-flight (Track D §5) with a structured shortfall rather than silently degrading durability.

## 5. Extracted ideas — mapping to ID

| Precedent mechanism                         | Track B counterpart        | Verdict for ID                                                              |
| ------------------------------------------- | -------------------------- | --------------------------------------------------------------------------- |
| Falcor `$ref` / `$atom` / `$expires`        | §3 (`IDEA-0445` / `#7612`) | **Adapt** with bounded range caps and zero-leak unauthorized-path elision   |
| JetStream pull consumers & `MaxAckPending`  | §1.2 streaming store port  | **Steal** credit/pull backpressure as a mandatory streaming-port invariant  |
| SQLite WAL bounded read transactions        | §1.2 local-first hub store | **Steal** explicit read-tx timeouts + periodic `TRUNCATE` checkpoint policy |
| Parquet + Iceberg field-ID schema evolution | §1.2 cold analytic archive | **Steal** numeric field IDs and background small-file compaction targets    |
| Fail-closed `StorageClass` binding          | §6 `id.storage-needs/v1`   | **Adapt** fail-closed operator binding with pre-flight shortfall reporting  |

## 6. Annotations on the frozen Track B record

- **Annotation B7 (Track B §1.2 — Missing backpressure contract):** `backpressure` appears **0** times in Track B. Because ID mixes fast local/central event producers with heterogeneous consumers (indexers, GraphBLAS analytics, remote mirrors), the streaming store port (`IDEA-0014`) must require pull/credit-based flow control (following NATS JetStream pull consumers) and define overflow behavior (drop, spill-to-disk, or pause producer).
- **Annotation B8 (Track B §1.2 — Missing Parquet/Iceberg schema evolution and compaction policy):** `schema evolution` appears **0** times in Track B. Cold-archiving graph journals and telemetry to Parquet/S3 without numeric field IDs (Iceberg spec) and a small-file compaction budget will either corrupt longitudinal queries on schema change or trigger S3 request-cost cliffs.
- **Annotation B9 (Track B §3 & §6 — Zero-leak Falcor sentinels and fail-closed `id.storage-needs/v1`):** Track B §3's Falcor path-set contract should explicitly prohibit leaking object existence via `$type: "error"` on unauthorized paths (aligning with Track C §2.2), and §6's `id.storage-needs/v1` (currently mentioned once) needs a fail-closed binding rule when an operator's store cannot satisfy declared durability or consistency invariants.

## 7. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** Netflix Falcor JSON Graph specification (`$ref`, `$atom`, `$error`, path sets): <https://netflix.github.io/falcor/documentation/jsongraph.html>
- **S2.** SQLite Write-Ahead Logging (WAL) specification (checkpoint starvation and reader pinning): <https://www.sqlite.org/wal.html>
- **S3.** NATS JetStream concepts (streams, pull/push consumers, `MaxAckPending` flow control): <https://docs.nats.io/concepts/jetstream>
- **S4.** Redpanda architecture overview (thread-per-core streaming engine, Kafka API compatibility): <https://docs.redpanda.com/streaming/current/get-started/architecture/>
- **S5.** Apache Parquet file format specification (columnar encoding and row groups): <https://parquet.apache.org/docs/file-format/>
- **S6.** Apache Iceberg table specification (numeric field IDs, schema evolution, snapshot manifests): <https://iceberg.apache.org/spec/>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md` (§1, §3, §6).
  | Precedent mechanism | Track B counterpart | Verdict for ID |
  | --- | --- | --- |
  | Falcor `$ref` / `$atom` / `$expires` | §3 (`IDEA-0445` / `#7612`) | **Adapt** with bounded range caps and zero-leak unauthorized-path elision |
  | JetStream pull consumers & `MaxAckPending` | §1.2 streaming store port | **Steal** credit/pull backpressure as a mandatory streaming-port invariant |
  | SQLite WAL bounded read transactions | §1.2 local-first hub store | **Steal** explicit read-tx timeouts + periodic `TRUNCATE` checkpoint policy |
  | Parquet + Iceberg field-ID schema evolution | §1.2 cold analytic archive | **Steal** numeric field IDs and background small-file compaction targets |
  | Fail-closed `StorageClass` binding | §6 `id.storage-needs/v1` | **Adapt** fail-closed operator binding with pre-flight shortfall reporting |
