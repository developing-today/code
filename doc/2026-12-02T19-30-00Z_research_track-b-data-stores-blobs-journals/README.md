# Track B Research — Data: Stores, Graphs, Blobs, Journals, Storage Abstraction & Namespaces

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`, Phase 1 — Track B; `Refs #18437`)
- **Commissioning Prompt:** `doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md` §0 & §Phase 1 Track B (PR `#18435`, merge `423d430b`)
- **Target Repo Path:** `doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`
- **Verification Snapshot:** `2026-12-02T19:42Z` (verified `2026-12-02T20:10Z` against `main` and live GitHub issue states) against `developing-today/code` `main` (post-PR `#18429` & Phase 0 PR `#18442`, `idea-inventory.toml` 457 entries `IDEA-0001..IDEA-0457`) plus live read-only GitHub API, crates.io API, and official vendor documentation checks.
- **Method & Citation Discipline:** Every internal claim cites a verified file path and line range on `main` or a live GitHub issue number. Every external system cites a live-verified repository, crate, or documentation URL (or an explicit `[Bibliographic reference; full text not fetched on VM]` tag for paywalled/historical literature). Every unmeasured latency/cost projection or architectural hypothesis is explicitly marked **`[Speculation]`**.

---

## Executive Summary & Existing Corpus Baseline

The ID project already possesses a substantial, unusually disciplined storage and graph foundation on `main`. This research track **builds directly on** — rather than duplicating — the existing living research chapters in `pkgs/id/book/research/` and the landed Rust primitives across `id-core`, `id-store`, `id-worlds`, and `id-caps`:

| Existing `main` Asset                                                                                                                                                                                 | What It Already Establishes (Do Not Re-Derive)                                                                                                                                                                                                         | Gap Closed by Track B                                                                                                                                                                                                                                                                                              |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `pkgs/id/ARCHITECTURE.md:243-304` & `id-core/src/port.rs:1-377`                                                                                                                                       | Seven separate port traits (`PORT_CONTRACT_VERSION = 2`: `RecordStorePort`, `BlobStorePort`, `EventLogPort`, `WorldStorePort`, `ObjectBucketPort`, `MessageStreamPort`, `RequestTransportPort`); zero flattening; structured `PortError::Unsupported`. | Concrete backend evaluation & quantitative matrix across local SQLite/redb/Turso/IndexedDB, hub-and-spoke topologies, **Redpanda** (`IDEA-0443`), **NATS/JetStream** (`#10215`), **Parquet + S3/R2** & **SQLite-in-S3** (`IDEA-0444`), and honest flat files.                                                      |
| `pkgs/id/book/research/store.md` & `id-store/src/{port_adapter.rs,turso.rs}`                                                                                                                          | `redb` vs `turso-libsql-http` capability profiles (`AtomicScope`, `CommitAmbiguity`), IndexedDB request-batch adoption verdict (`IDEA-0011`, `#9082`), `#15538` owner ruling moving hosted tenancy to per-tenant D1.                                   | Full TB-scale cost arithmetic (R2 \$15/TB-mo vs D1 \$750/TB-mo), Redpanda archive/BSL-1.1 hazard, NATS Leaf-Node local-first bridging, Litestream & HTTP-VFS range-read trade-offs.                                                                                                                                |
| `pkgs/id/book/research/{graph.md,research-graph.md,research-discovery-search.md}` & `id-core/src/graph/{record.rs,query.rs,navigation.rs,version.rs}` & `id-store/src/graph_index.rs`                 | Signed CBOR triple records, SPO/POS/OSP rebuildable `redb` indexes, `#7612` `NavGraph`, B14 CRDT deferral, Atlas derived-index visibility & BM25 rank-leak defense (`IDEA-0240`).                                                                      | Broad graph-tech survey (Neo4j, archived KuzuDB, BSL SurrealDB, SSPL/AGPL FalkorDB, Oxigraph, CozoDB, Datafrog, Differential Dataflow, CRDT-graph hybrids), **SuiteSparse:GraphBLAS** (`IDEA-0442`) boundary + capability masking + CC-BY-NC-4.0 wrapper trap, and **empirical Rust Falcor audit** (`IDEA-0445`).  |
| `pkgs/id/book/research/research-media.md` & `id-store/src/{media.rs,content_store.rs,bucket_locator.rs,graph_gc.rs,reference_generation.rs}`                                                          | `media.put` (`256 MiB` cap, 30-day grace), `ContentStore::ingest` (`raw-blake3-256`, `1 GiB` cap), tenant-opaque `LocatorBook`, two-phase `ReferenceIndex` GC fence, never-reused `GenerationAuthority` `PhysicalKey`.                                 | Unified first-class **Generic Blob Object** (`id.blob/v1`, `IDEA-0450`) with typed graph lineage (`id/succeeds`, `id/derives-from`, `id/thumbnail-of`, `id/caption-for`), Bao 16 KiB streaming, convergent-encryption vs keyed-dedup security analysis, unified GC roots, and P2P + S3 replication.                |
| `id-worlds/src/world_store.rs`, `id-store/src/{chain.rs,session_checkpoint.rs}` & `scale.md`                                                                                                          | Flat fsynced `journal.jsonl` (`FileJournal`, 193 unbatched appends/s before `#8239`), `p2panda::Header<ChainExt>` author chains, `session.checkpoint` (256 frames / 2,000 ms).                                                                         | **Graph-Native App Journal** (`id.journal/v1`, `IDEA-0449`): `(starting_id, latest_id)` fast-resume contract, checkpoint attestation chains, **4-layer defense against predecessor-claim forgery** under accept-all ingest (`IDEA-0005`), and honest flat-file exceptions + batch bridge.                          |
| `id-caps/src/world_caps.rs`, `id-core/src/{id_namespace.rs,namespace_definition.rs,petname.rs}`, `id-store/src/{namespace_registry.rs,name_candidates.rs,name_lens.rs}`, `book/research/lifecycle.md` | `kv`/`blob` host providers, two-core (`Content`/`Array`) namespace definitions, versioned `RegistryState`, collision-preserving `NameCandidateStore`, deterministic `Lens` projections, UTS #39 confusable-protected `Petnames`.                       | **Operator-Chosen Storage Needs Declaration** + strict Track D `fs.path.scoped`/`fs.host.explicit` escape hatch; end-to-end `"enter the chess world"` graph-native namespace resolution unifying Stiegler/Spritely petname overrides, multi-upstream composition, Jini-style expiring leases, and offline caching. |

### Six Headline Empirical Findings (2026-12-02 Live Verification)

1. **Zero Maintained Rust Falcor Crates Exist (`IDEA-0445`):** Live queries of `crates.io` (`q=falcor`, `q=json-graph`, `q=jsongraph`) and GitHub (`falcor language:rust`) confirm **zero** Rust crates implement Netflix Falcor's JSON Graph / path-set / Model / Router protocol (`falcorn-*` is an unrelated WSGI/ASGI HTTP server; `jsongraph v0.1.0` is the unrelated JGF graph file format; `Netflix/falcor` is JS-only and effectively dormant). Do **not** confuse Netflix Falcor with **FalkorDB** (`FalkorDB/FalkorDB`, Rust+C, SSPL-1.0/AGPL-3.0, OpenCypher over GraphBLAS; client `falkordb v0.11.4`). **Verdict:** clean-room implement Falcor-style path-set lowering directly over `id-core/src/graph/{navigation.rs,query.rs}` (~800–1,500 LOC).
2. **Redpanda Licensing & Archive Hazard (`IDEA-0443`):** `redpanda-data/redpanda` (`v26.2.2`) was **archived read-only on GitHub on 2026-11-12** and is licensed under **BSL 1.1 / Redpanda Community Edition License**, explicitly prohibiting commercial multi-tenant _"Streaming or Queuing Service"_ offerings where third parties cause topic creation. **Verdict:** treat Redpanda strictly as an optional external Kafka-wire enterprise connector behind `MessageStreamPort` (`rdkafka v0.40.0`); standardize ID's native replication spine on **Apache-2.0 NATS + JetStream** (`nats-io/nats-server v2.15.3`, `async-nats v0.53.0`, built-in Leaf Nodes for local-first edge-to-hub bridging).
3. **SuiteSparse:GraphBLAS Is Apache-2.0, But Its Top Rust Crate Is Non-Commercial (`IDEA-0442`):** Upstream `DrTimothyAldenDavis/GraphBLAS` (`v10.5.3`/`10.5.4`, Apache-2.0) and `GraphBLAS/LAGraph` (`v1.2.2`, BSD-3-Clause) are permissively licensed, **but** the most downloaded Rust wrapper `code-sam/graphblas_sparse_linear_algebra` (`v0.63.1`) is licensed under **CC-BY-NC-4.0 (Non-Commercial)**. **Verdict:** never depend on `graphblas_sparse_linear_algebra`; build an optional Apache-2.0 minimal `bindgen` FFI accelerator behind a capability-masked `GraphAcceleratorPort`.
4. **Embedded Graph Ecosystem Churn (`KuzuDB` Archived; `SurrealDB` BSL-1.1):** `kuzudb/kuzu` was **archived on 2025-10-10** (`v0.11.3`), `cozodb/cozo` has been idle upstream since `2024-12-04`, `surrealdb/surrealdb` (`v4.0.1`) is **BSL 1.1** (prohibiting Database Service until `2030-01-01`), and `earthstar-project/willow-rs` moved to `https://codeberg.org/worm-blossom/willow_rs`. Permissive, actively maintained Rust graph/dataflow primitives are **`id-store/src/graph_index.rs`** (in-house), **`oxigraph` (`v0.5.13`, Apache-2.0)**, **`datafrog` (`v2.0.1`, Apache-2.0)**, **`differential-dataflow` (`v0.26.1`, MIT)**, **`loro` (`v1.19.1`, MIT)**, and **`automerge` (`v0.12.0`, MIT)**.
5. **50× Cloud Storage Cost Cliff Proves Tiering Mandatory (`IDEA-0444`):** Live verified Cloudflare pricing shows **D1 at \$0.75/GB-mo (\$750/TB-mo)** vs **R2 Standard at \$0.015/GB-mo (\$15/TB-mo, \$0 egress)** and **R2 Infrequent Access at \$0.01/GB-mo (\$10/TB-mo)**. Storing blobs or multi-TB cold graph history in relational rows costs **50×–75×** more than tiered `BlobObject` + compacted Parquet/Iceberg on S3/R2.
6. **Heavy-Use + Local-First P2P Equivalence Is Achieved via Port Binding, Not Compromised Semantics:** Every design below preserves the invariant from `PROMPT.md` §0 and `IDEA-0021`: a user hosting a single `id` node on their laptop with `redb` + local `.iroh-store/` blobs and inviting a friend via iroh ticket uses **zero central infrastructure**, while an operator running hundreds–thousands of concurrent users over terabytes binds the _identical_ app storage needs to per-tenant D1/Postgres + NATS JetStream + Litestream/R2 + compacted Parquet + optional GraphBLAS without rewriting a single line of Roc app code.

---

## 1. Store Pluralism Behind Separate Store Ports (`IDEA-0014`, `#10192`, `#10194`)

### 1.1 The Non-Flattening Architectural Invariant

ID's store-port architecture is already codified in `pkgs/id/crates/id-core/src/port.rs:23-377` (`PORT_CONTRACT_VERSION = 2`) and `pkgs/id/ARCHITECTURE.md:243-304` (verified by `pkgs/id/tests/store_port_boundary.rs`). Seven ports remain strictly separate:

```text
RecordStorePort     (key/value, ordered scans, multi-record or whole-DB atomic batches)
BlobStorePort       (immutable content-addressed bytes, Bao range reads)
EventLogPort        (signed p2panda/ID event chains, forks, waiting pool, admission pipeline)
WorldStorePort      (world journals, snapshots, installed WASM modules)
ObjectBucketPort    (S3/R2 object puts/gets/range reads, generation-fenced deletes)
MessageStreamPort   (ordered durable feeds, consumer offsets, ack/redelivery, fan-out)
RequestTransportPort(RPC / signed-receipt delivery)
```

Two hard rules govern every backend evaluated below (`id-core/src/port.rs:9-13`, `id-store/src/port_adapter.rs:17-35`):

1. **One Adapter, One Port (No Flattening):** Even when two ports share physical infrastructure (e.g., `redb` backs both `iroh-blobs` metadata and `EventStore`; NATS JetStream offers both Streams and KV/Object buckets), each port has an independent adapter, independent authority boundary, and independent failure contract.
2. **Explicit Negotiation, Never Silent Emulation:** Every adapter publishes a `PortDescriptor` (`SemanticGuarantees { durable, ordered, atomic_outbox, exactly_once }`, `AtomicScope`, `CommitAmbiguity`, `PortLimits`). Callers negotiate capabilities _before_ side effects via `id_core::port::negotiate`. Unsupported semantics (e.g., whole-DB atomicity over HTTP without an interactive transaction, or `exactly_once` on NATS JetStream) MUST return structured `PortError::Unsupported`, never silently downgrade.

Furthermore, per `#10194` (`IDEA-0012`), **five configuration planes remain orthogonal**: `PeerClass`, `LinkKind`, `StorageProfile`, `DataTier` (`hot` / `warm` / `cold` / `backup`), and `NamespaceRegistry`. Choosing a storage backend for a tier NEVER implicitly grants trust, federation visibility, or namespace authority.

### 1.2 Backend Family Deep Dive

#### A. Local Embedded Stores (`redb`, SQLite WAL, libSQL/Turso, IndexedDB)

- **`redb` (`cberner/redb` `v5.0.0`, Apache-2.0, pure Rust, 17.9M+ crates.io downloads):** Currently backs ID's native `EventStore`, `GraphIndex` (`id-store/src/graph_index.rs`), `DefaultHomeStore`, and `iroh-blobs` metadata (`FsStore`). Copy-on-write (COW) B-trees with MVCC snapshots, zero-copy reads, strict ACID whole-database commits (`CommitAmbiguity::Definitive` in `id-store/src/port_adapter.rs:221`), and **zero C/SQLite dependency** (enforced in `id-store/src/store_traits.rs:23` by `test_the_lock_has_no_sqlite_with_logsync_wired` for the sync stack). Ideal native single-node default for `RecordStorePort` and `EventLogPort`. Limitation: single-writer-per-file lock and higher write amplification on tiny unbatched commits than WAL-append stores; group-commit batching (`#8239`) is essential at high write rates.
- **SQLite in WAL Mode (`PRAGMA journal_mode=WAL`, Public Domain, verified via `sqlite.org/wal.html`):** Single writer + concurrent non-blocking readers via write-ahead log (`-wal` + `-shm`). Excels when operators need rich ad-hoc SQL indexing, FTS5 (`atlas-search`), Litestream continuous S3 backup, or standard SQLite tooling. Caution: ID's `redb` default avoids C ABI bloat in core P2P binaries, so SQLite belongs behind an opt-in Cargo feature / backend crate (`id-store-sqlite`), never forced into the minimal P2P binary.
- **libSQL (`tursodatabase/libsql` `v0.10.0` crate / `libsql-server-v0.24.32`, MIT, C fork) & Turso Database (`tursodatabase/turso` `v0.8.4` / `turso v0.9.0-pre.8`, MIT, pure-Rust SQLite rewrite formerly Limbo):**
  - `id-store/src/turso.rs` (`1,825` lines) already implements the Hrana v2 HTTP pipeline (`POST {base}/v2/pipeline`) and `TenantStore` row layer (`STORE_TABLES` single-value + multimap SQL tables).
  - **Critical Corpus Reconciliation (`IDEA-0030` vs `#15538` / `IDEA-0433`):** On `2026-11-26` (owner ruling recorded on `#14866`/`#15538`), ID's _Cloudflare hosted_ tenancy target moved from per-user Turso to **per-tenant Cloudflare D1** (`#15538`), superseding `#15494` (`IDEA-0433`). However, `IDEA-0030` (porting `EventStoreBackend` ingest semantics onto the SQL row layer) remains high-value because the **same SQL row layer** serves self-hosted `sqld`/libSQL, local SQLite WAL, Turso Rust embedded replicas, AND D1 (with only the transport driver swapped: `HttpTransport` vs local SQLite vs D1 binding!).
  - Note: `tursodatabase/turso` (`v0.9.0-pre.8`, async/io_uring pure Rust) is still pre-1.0; track it as an experimental pure-Rust SQLite engine, but pin production SQLite adapters to stable SQLite3 / libSQL / D1 until Turso reaches 1.0 stability.
- **IndexedDB Browser Profile (`IDEA-0011`, `#9082`, `book/research/store.md`):** Already evaluated via Chromium conformance fixture (`port-v1.json`, 25 steps, `atomic_scope = whole-database` request-batch API, `durable = true` across adapter reopen, NOT proven across OS crash or browser eviction). Role: opt-in browser origin-local offline projection and draft store, with UI required to disclose unsynced local-only status and offer peer/export backup.

#### B. Central Hub Connecting Many SQLite-Level Spokes (Hub-and-Spoke Sync Topologies)

When 100–10,000 local-first users run SQLite/`redb` nodes on laptops/phones and optionally sync through a central or community hub, four hub-and-spoke architectures compete:

| Hub-and-Spoke Pattern                                                   | Mechanism                                                                                                                                                                                        | Conflict / Catch-Up Semantics                                                                                                                           | ID Security & Local-First Verdict                                                                                                                                                                                                                                                           |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. ID-Native Signed-Event Sync (`/id-sync/1` + B09, `IDEA-0013`)**    | Spokes run local `redb`/SQLite; hubs run per-tenant D1 (`#15538`), Postgres (`#10175`), or `redb`+NATS. Sync exchanges signed CBOR event envelopes & range digests; blobs pull via `iroh-blobs`. | Accept-all ingest (`IDEA-0005`), deterministic writer-set views (`IDEA-0008`), explicit fork proofs (`IDEA-0126`), resumable checkpoints (`IDEA-0206`). | **PRIMARY ARCHITECTURE.** Works identically peer-to-peer (zero hub) OR spoke-to-hub. Preserves `IDEA-0006` (reconstruction is admission) and `IDEA-0021` (peer/hosted equivalence).                                                                                                         |
| **2. Turso/libSQL Embedded Replicas (`sqld` Hub → Local SQLite Spoke)** | Local SQLite file pulls WAL frames over HTTP/gRPC from hub primary; local reads are sub-millisecond, writes forward synchronously to hub primary.                                                | Single-primary linearizable WAL order; **offline writes are impossible** without an out-of-band queue.                                                  | **GOOD FOR READ-HEAVY HUB CACHES / EDGE REPLICAS ONLY.** Violates local-first offline authoring if used as the primary write store; fits `IDEA-0036` read-replica spill.                                                                                                                    |
| **3. Per-Tenant D1 Hub + Native Bridge (`#15538`, `IDEA-0089`)**        | Cloudflare Workers route each tenant to an isolated SQLite-backed D1 DB (`100k` DBs included on Paid plan, `$0.75/GB-mo`). Native spokes sync via HTTPS/WSS bridge (`#5811`).                    | Signed event log stored verbatim in D1; bridge exchanges causal frontiers and signed batches.                                                           | **PRIMARY CLOUDFLARE HOSTED HUB SHAPE.** Strong tenant isolation and low idle cost, provided blobs & cold archives live in R2 (`$15/TB-mo`), never D1!                                                                                                                                      |
| **4. `cr-sqlite` (`vlcn-io/cr-sqlite v0.16.3`, MIT)**                   | Loadable SQLite C extension turning tables into Conflict-Free Replicated Relations (CRR) with column-level LWW + causal Lamport clocks (`crsql_changes`).                                        | Automatic multi-master row/column merge on reconnect; **no per-operation Ed25519 signature or capability gate** inside CRR rows.                        | **REJECT FOR AUTHORITATIVE ID STORE.** Violates `IDEA-0006` (reconstruction is admission), cannot protect against forged/unauthorized writes or double-spends, and duplicates ID's B14 CRDT boundary (where CRDTs belong _inside_ signed event payloads for specific content classes only). |

**Hub-and-Spoke Scale Rule:** Never let a single SQLite/D1 database become a shared multi-tenant write bottleneck for thousands of worlds. Partition hubs **one database per tenant or per world** (matching `#15538` and `IDEA-0034`/`IDEA-0036` single-writer spill), connecting cross-world traffic through the hub's **MessageStreamPort** (NATS JetStream) and **ObjectBucketPort** (R2/S3).

#### C. Log / Stream Stores as Graph-Change Feeds & Replication Spines (`MessageStreamPort`)

##### 1. Redpanda (`IDEA-0443`) — Deep Technical & Licensing Audit

- **Architecture:** C++20 engine built on the **Seastar** thread-per-core shared-nothing reactor framework (pinned cores, lock-free queues, DMA/direct I/O via `io_uring`/AIO, zero JVM GC pauses, Raft consensus replacing ZooKeeper). Wire-compatible with the Apache Kafka protocol (Rust client `rdkafka v0.40.0`, 46.4M+ downloads). Supports **Tiered Storage (Shadow Indexing)** offloading sealed log segments to S3/R2 while serving historical reads seamlessly, plus key-based **log compaction** (retaining latest value per key).
- **Verified Repo & License Hazard (Live Check `2026-12-02`):**
  - `redpanda-data/redpanda` (`12,673★`, latest tag `v26.2.2`) was **archived read-only on GitHub on `2026-11-12`** (issues moved to `redpanda-data/community`).
  - Its license (`licenses/bsl.md` & Redpanda Community Edition License) is **BSL 1.1** (4-year change date) with an Additional Use Grant explicitly prohibiting running Redpanda for a **"Streaming or Queuing Service"**: _"a commercial offering that allows third parties ... to access the functionality of the Licensed Work by performing an action directly or indirectly that causes the creation of a topic in the Licensed Work."_
  - **Consequence for ID:** If a hosted ID operator dynamically creates one Redpanda topic per user world or tenant, **they risk violating Redpanda's BSL 1.1 restriction** (unless purchasing commercial Redpanda Enterprise licensing or multiplexing all tenants onto static operator-managed topics with tenant partitioning). Furthermore, Redpanda's hardware footprint (recommended multi-core, dedicated NVMe, 3-node Raft quorum) is utterly unsuitable for a single laptop running local-first P2P.
- **Verdict for Redpanda:** **Support strictly as an optional enterprise `MessageStreamPort` adapter speaking standard Kafka wire protocol** (`id-stream-kafka`, usable with Redpanda, Apache Kafka, AutoMQ, or WarpStream) for very high-throughput (>100k events/s) multi-TB central hub deployments with partitioned static topics (`id.graph.events.v1`, partitioned by `LogicalGraphId` hash) and S3 tiered storage. Do **not** couple ID core to Redpanda-specific admin APIs or bundle Redpanda for local/community deployments.

##### 2. NATS + JetStream (`#10215` / `IDEA-0154`) — Deep Technical Audit

- **Architecture (Verified Live `2026-12-02`):** `nats-io/nats-server` (`v2.15.3`, `21,290★`, **CNCF Apache-2.0**, single ~20 MB static Go binary, zero external dependencies). Official Rust client `async-nats` (`v0.53.0`, `54.0M+` downloads, Apache-2.0).
  - **Subject-Based Hierarchical Routing:** Subjects like `id.v1.world.<world_id>.events.<kind>` allow wildcard fan-out (`id.v1.world.abc.>`) without creating heavyweight per-world topics!
  - **JetStream Persistence:** Built directly into `nats-server`; Raft-replicated streams (`R=1` local, `R=3`/`R=5` hub cluster), file or memory storage, retention by limits/interest/work-queue, **stream mirroring and sourcing** (aggregating many spoke streams into a hub super-stream!).
  - **Leaf Nodes (The Killer Feature for ID's Local-First-to-Hub Continuum):** Verified from `nats-io/nats.docs/running-a-nats-service/configuration/leafnodes/README.md`: a local/edge `nats-server` runs as a **Leaf Node** with its own local JetStream storage and local authentication, opening an **outbound-only** connection (NAT-friendly, no inbound port required!) to one or more remote hub clusters, exporting/importing ONLY explicitly permitted subjects. When offline, local clients continue reading/writing local JetStream; on reconnect, JetStream mirrors/sources reconcile automatically!
  - **JetStream KV & Object Store:** Built atop JetStream streams; under `IDEA-0014` non-flattening rules, if used at all, they MUST bind behind separate `RecordStorePort` / `ObjectBucketPort` adapters (NOT silently merged into `MessageStreamPort`), and Object Store is bounded to small/medium operational artifacts, not multi-TB media (where S3/R2 wins).
  - **Contract Honesty (`#10215`):** JetStream provides **at-least-once** consumer delivery with explicit `Ack` / `Nak` / redelivery and short-window publish deduplication (`Nats-Msg-Id`), NOT end-to-end `exactly_once` across arbitrary sinks. Per `id-core/src/port.rs`, the NATS adapter MUST declare `ordered = true` (per stream), `durable = true`, `atomic_outbox = false`, `exactly_once = false`, relying on ID's immutable signed `EnvelopeId` + `#10214` outbox for idempotency.
- **Verdict for NATS + JetStream:** **PRIMARY `MessageStreamPort` SPINE** for community hubs, regional clusters, live-query fan-out, and edge-to-hub Leaf Node bridging — cleanly unblocking `#10215` (`IDEA-0154`) and fitting both 1-node local servers and multi-region hub clusters under Apache-2.0.

#### D. Apache Parquet & S3-Compatible Object Buckets (`IDEA-0444`, `ObjectBucketPort`)

Live-verified pricing (`2026-12-02`) makes the economic imperative stark:

- **Cloudflare R2 (`developers.cloudflare.com/r2/pricing/`):** Standard **\$0.015/GB-mo (\$15/TB-mo)**, Infrequent Access **\$0.010/GB-mo (\$10/TB-mo + \$0.01/GB retrieval)**, Class A (PUT/POST/LIST) **\$4.50/million**, Class B (GET/HEAD) **\$0.36/million**, Internet Egress **\$0.00/GB**.
- **AWS S3 Standard (`us-east-1`, reference benchmark `[Speculation]` — live page uses dynamic JS price tokens; historical published US-East-1 list rates):** ~\$0.023/GB-mo (~\$23/TB-mo), PUT/LIST ~\$5.00/million, GET ~\$0.40/million, Internet Egress ~\$0.09/GB (first 100 GB free; 10 TB/mo egress = ~\$900/mo on S3 vs **\$0/mo on R2**!).
- **Cloudflare D1 (`developers.cloudflare.com/d1/platform/pricing/`):** **\$0.75/GB-mo (\$750/TB-mo)**, \$1.00/million rows written, \$0.001/million rows read.

##### Pattern 1: Compacted Parquet Files (+ Apache Iceberg) on S3/R2

- **Ecosystem (Verified):** `apache/parquet-format v2.14.0`, Rust `parquet v60.2.0` (`101.5M+` downloads, Apache-2.0, `apache/arrow-rs`), `iceberg v0.11.0` (`5.3M+` downloads, Apache-2.0, `apache/iceberg-rust`).
- **The Small-File Problem (Quantitative Proof):** Writing 1 Parquet file per graph event or per 10-second flush across 10,000 worlds generates $8.64 \times 10^7$ PUTs/day ($\approx 2.6\text{ billion PUTs/month}$) $\rightarrow$ **\$11,700/month in R2 Class A PUT charges alone**, plus catastrophic metadata/footer scan latency!
- **Required Architecture — Tiered Compaction:**
  1. **Hot ingest (`redb` / SQLite / JetStream):** Buffers signed CBOR events and triples locally.
  2. **Micro-batch flush → Periodic Compaction:** Compact sealed history into **64–256 MiB Zstd-compressed Parquet files** (row groups of 64k–256k rows), sorted by `(tenant_scope, logical_graph_id, predicate, subject, seq)`.
  3. **Selective HTTP `Range` Reads:** Parquet stores its Thrift footer at the **end of the file** (`apache/parquet-format/README.md`). A reader fetches the trailing 64 KiB footer via one HTTP `Range` GET, prunes non-matching row groups using column min/max statistics + optional Parquet Bloom filters on `envelope_id`/`subject`, and fetches ONLY the needed column chunks via coalesced `Range` GETs.
  4. **Atomic Manifests via Apache Iceberg (`iceberg-rust`) or Signed ID Snapshot Manifests:** Avoids S3 `LIST` scans and enables snapshot isolation + time-travel over cold graph history. For local-first P2P, a Parquet cold archive file is ALSO just a **content-addressed `BlobObject`** (`id.blob/v1`) verifiable via Bao!
  5. **Workloads Served:** Cold immutable event history (beyond hot window), bulk graph analytics/ML feature extraction, compliance/audit exports, and GraphBLAS CSR batch ingest. **NOT** for OLTP point writes (50–300 ms S3 PUT latency + immutability).

##### Pattern 2: Whole SQLite Files Parked in an S3/R2 Bucket

Two distinct sub-patterns exist — and conflating them causes data corruption!

1. **Write-Active Backup & Warm Recovery — Litestream (`benbjohnson/litestream v0.5.19`, Apache-2.0):**
   - Continuously streams committed SQLite WAL frames as incremental **LTX** files to S3/R2 (or local disk/SFTP), coordinating checkpoints via an internal `_litestream_lock` table (`litestream/README.md:99-105`), compacting LTX levels into periodic full snapshots.
   - **Consistency & Lock Discipline:** Strictly **single active writer** per SQLite file! Multi-writer against one S3 bucket causes split-brain LTX streams unless guarded by ID's **epoch write-lease fence** (`IDEA-0036` / `#2819`).
   - **Cost & RPO:** At 1-second sync interval for 1 active world: $86,400$ PUTs/day $\approx 2.6\text{M}$ PUTs/month = **\$11.70/mo on R2** (or at 10-second interval / idle-skip when zero writes: **<\$1.20/mo/world**!), with ~\$15/TB-mo storage.
   - **Workload Fit:** Disaster recovery, point-in-time recovery, and cheap cross-host failover/restore drills (`#13744`) for local-first self-hosted VPS or single-writer community hubs.
2. **Read-Only Static Queryable Archives — SQLite-over-HTTP Range VFS (`phiresky/sql.js-httpvfs` Apache-2.0; `psanford/sqlite3vfshttp` MIT; Rust VFS trait `rkusa/sqlite-vfs` / `orbitinghail/sqlite-plugin`; AVOID `darkskygit/sqlite-vfs-http` which is AGPL-3.0!):**
   - Client/browser opens a remote immutable SQLite DB on S3/R2/CDN and translates SQLite B-tree page reads (`1–4 KiB` pages) into HTTP `Range` requests with sequential read-ahead (`sql.js-httpvfs/README.md:437-461`).
   - **Mandatory Preparation:** `PRAGMA journal_mode = DELETE; PRAGMA page_size = 4096; VACUUM;` (or `page_size = 1024` for high-fanout point lookups), published as an **immutable content-addressed object** (or ETag-pinned snapshot — mutating a file in-place while readers traverse B-tree pages causes `SQLITE_CORRUPT`!).
   - **Latency Profile:** A 4-level B-tree point lookup takes 3–5 sequential HTTP `Range` RTTs (~60–250 ms cold; 1–2 RTTs once root/interior pages cache in RAM `[Speculation]`).
   - **Workload Fit:** Zero-server read-only published world archives, static gallery indexes, historical encyclopedias/wikis served directly from R2/CDN or `iroh-blobs` Bao ranges!

#### E. Plain Flat Files — Where They Honestly Win

Flat files are NOT legacy debt when matched to append/stream/immutable semantics (`id-core/src/port.rs` allows honest flat-file implementations behind `BlobStorePort`, `WorldStorePort`, and archive formats):

1. **Content-Addressed Immutable Blob Packs & Outboards (`.iroh-store/`):** Zero database write-amplification; OS page cache + `sendfile`/zero-copy mmap + Bao chunk verification directly on files.
2. **Crash-Only Sequential Write-Ahead Staging / Group-Commit `FileJournal` (`id-worlds/src/world_store.rs`):** Sequential `O_APPEND` + `fdatasync` group commit achieves orders-of-magnitude higher sustained write throughput on NVMe/HDD than random-page COW B-trees when buffering bursts before batch-indexing.
3. **High-Frequency Raw Telemetry / Replay Capture (> 1k–10k events/s):** Detailed in §5.4 (with batch-ingest bridge to graph journals).
4. **Sneakernet / Air-Gapped Transfer (`IDBUNDLE` v1 `id-core/src/idbundle.rs`, BagIt RFC 8493 exports):** Single self-contained verified file copyable over USB/SD card with zero running daemons.
5. **Zero-Daemon CLI Tools & Ephemeral Scratch:** Temporary sort spills, decode buffers, and one-shot migrations.

### 1.3 Mandatory Store Pluralism Comparison Matrix

> **Honesty Note:** Measured ID figures cite `pkgs/id/book/research/scale.md` (Ryzen 7 7840U, NVMe). Industry/architectural latency envelopes not yet benchmarked inside `pkgs/id` are explicitly marked **`[Speculation]`**. Cloud storage prices reflect live-verified `2026-12-02` Cloudflare R2/D1 rates; AWS S3 egress/storage figures are reference list-price estimates.

| Backend                                                          | ID Port Kind (`IDEA-0014`)                      | Consistency Model                                                                         | Read / Write Latency (p50 / p99)                                                                                             | Offline Behavior                                                                              | Cost at 1 TB Scale (Storage + Ops/Egress)                                                                                                    | Operational Complexity                                       | Local-First P2P Fit                                                    | Exact ID Workload Fit                                                                                                         |
| ---------------------------------------------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ | ---------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| **`redb` (`v5.0.0`, embedded)**                                  | `RecordStorePort`, `EventLogPort`               | Strict serializable ACID (single writer, MVCC readers); `Definitive` commit               | R: `5–50 µs` / `<0.5 ms`; W (batched): `0.5–5 ms` / `5–20 ms` `[Speculation]`                                                | **100% Native Offline**                                                                       | **\$0 cloud** (local NVMe ~\$10–\$30/TB amortized); zero egress                                                                              | **Trivial** (in-process, zero daemon, zero C deps)           | **Gold Standard** (current ID default)                                 | Hot local graph, `EventStore`, `GraphIndex` SPO/POS/OSP, `DefaultHomeStore`, `iroh-blobs` metadata                            |
| **SQLite WAL (embedded)**                                        | `RecordStorePort`, `EventLogPort`               | Serializable ACID (single writer, concurrent WAL readers); `Definitive`                   | R: `5–50 µs` / `<1 ms`; W (WAL group commit): `0.1–2 ms` / `5–15 ms` `[Speculation]`                                         | **100% Native Offline**                                                                       | **\$0 cloud** (local NVMe); optional Litestream R2 DR +\$15/TB-mo                                                                            | **Very Low** (in-process, C/Rust lib; WAL checkpoint tuning) | **Excellent** (pairs cleanly with Litestream DR)                       | Opt-in local SQL/FTS5 search (`atlas-search`), SQL/PGQ views, single-node VPS hubs                                            |
| **Turso / libSQL (`sqld` HTTP + Embedded Replicas)**             | `RecordStorePort`, `EventLogPort` (`IDEA-0030`) | Linearizable primary; eventual read replicas; `Unknown` commit on HTTP timeout            | Local replica R: `<1 ms`; Remote HTTP W: `15–60 ms` / `80–250 ms` `[Speculation]`                                            | Reads offline on replica; **writes require hub** (or separate local queue)                    | Managed cloud ~\$750–\$1,000/TB-mo `[Speculation]`; self-hosted `sqld` = VM+NVMe cost                                                        | **Low–Medium** (daemon + HTTP token auth)                    | **Hybrid only** (hub read-replica, not P2P writer)                     | Self-hosted regional read replicas, multi-spoke SQL hubs (note: Cloudflare hosted moved to D1 `#15538`)                       |
| **Cloudflare D1 (Per-Tenant, `#15538`)**                         | `RecordStorePort`, `EventLogPort`               | Serializable per-tenant SQLite; global read-replication optional                          | R: `2–15 ms`; W: `10–40 ms` / `60–150 ms` `[Speculation]`                                                                    | **Online hub only** (syncs to offline native spokes via `#5811` bridge)                       | **\$750/TB-mo** (`$0.75/GB-mo` verified) + `$1.00/M` rows written; 100k DBs incl.                                                            | **Very Low** (serverless managed)                            | **Hub Backstop Only** (never required for P2P)                         | **Hot small per-tenant event/metadata DBs ONLY** (keep <1 GB/tenant; offload blobs/history to R2!)                            |
| **IndexedDB (`IDEA-0011`, `#9082`)**                             | `RecordStorePort` (browser v2)                  | Whole-DB atomic request-batch; `Definitive` locally; evictable unless persisted           | R: `0.5–5 ms`; W: `2–15 ms` / `20–80 ms` `[Speculation]`                                                                     | **Offline browser cache/drafts** (eviction risk!)                                             | **\$0** (client device storage)                                                                                                              | **Low** (browser built-in; cross-engine quirks)              | **Browser Edge Projection** (not sole durable copy)                    | Offline web app projections, unsynced drafts with explicit sync-status UI                                                     |
| **Postgres (`#10175`, V4 contingent)**                           | `RecordStorePort`, `EventLogPort`               | MVCC Snapshot / Serializable; rich SQL + JSONB + `pgvector`                               | R: `0.5–5 ms`; W: `2–10 ms` / `15–50 ms` `[Speculation]`                                                                     | **Central hub only**                                                                          | Self-hosted NVMe or managed ~\$100–\$300/TB-mo + compute `[Speculation]`                                                                     | **Medium–High** (vacuum, HA Patroni, connection pooling)     | **Hub Only**                                                           | Large central multi-user hubs, relational analytics, contingent enterprise deployments                                        |
| **NATS + JetStream (`#10215`, Apache-2.0)**                      | `MessageStreamPort`                             | Raft linearizable per stream; **at-least-once** delivery (`exactly_once=false`)           | Pub/Sub: `0.2–2 ms`; JetStream R=3 ack: `2–10 ms` / `15–40 ms` `[Speculation]`                                               | **Excellent via Leaf Nodes** (local JetStream buffers offline, bridges outbound on reconnect) | Self-hosted NVMe (~3× replication = 3 TB raw for 1 TB logical) + low RAM                                                                     | **Low** (single static Go binary, self-healing Raft)         | **Excellent** (Leaf Nodes bridge local-first to hub natively!)         | **Primary graph-change feed, live query fan-out, edge-to-hub replication spine, session fan-out**                             |
| **Redpanda (`IDEA-0443`, BSL-1.1, Archived)**                    | `MessageStreamPort` (Kafka wire)                | Raft linearizable per partition; Kafka idempotent/tx producer; S3 tiered storage          | R/W (R=3 NVMe): `2–15 ms` / `20–60 ms`; Tiered S3 cold R: `50–250 ms` `[Speculation]`                                        | **No** (cluster-only; heavy RAM/NVMe)                                                         | 3× NVMe hot tier + R2/S3 cold (`$15–$23/TB-mo`) + **commercial license risk** for multi-tenant topics                                        | **High** (dedicated cores, NVMe tuning, BSL legal review)    | **Poor** (central enterprise only)                                     | Optional external Kafka-wire connector for >100k events/s central hub ingest pipelines ONLY                                   |
| **Parquet + Iceberg on S3/R2 (`IDEA-0444`)**                     | `ObjectBucketPort` (cold columnar)              | Immutable files + atomic Iceberg snapshot CAS                                             | Batch W: seconds–minutes; Range analytical R: `50–300 ms` / `0.5–3 s` `[Speculation]`                                        | Offline if local Parquet blob synced via Bao                                                  | **R2: \$15/TB-mo** (IA **\$10/TB-mo**) + **\$0 egress**; **S3: ~\$23/TB-mo + ~\$90/TB egress** `[Speculation]` (watch small-file PUT costs!) | **Medium** (requires background compactor + Iceberg catalog) | **Good as Immutable Blobs** (compacted archives sync via `iroh-blobs`) | **Cold graph history (>30–90d), TB-scale analytics, compliance archives, GraphBLAS bulk feed**                                |
| **Whole SQLite in S3/R2 (Litestream / HTTP-VFS, `IDEA-0444`)**   | `ObjectBucketPort` / `WorldStorePort` backup    | Single-writer LTX stream (Litestream, RPO ~1s) OR read-only immutable snapshot (HTTP-VFS) | Litestream local R/W: SQLite native; HTTP-VFS R: `60–250 ms` (3–5 Range RTTs) `[Speculation]`                                | Litestream local node **100% offline**; HTTP-VFS needs network/CDN cache                      | **R2: \$15/TB-mo + \$0 egress** + ~\$1.20–\$11.70/mo/active-DB LTX PUTs                                                                      | **Low** (single binary sidecar / static CDN file)            | **Excellent for Single-Writer DR & Static Archives**                   | Single-node/VPS DR backups (`#13744`), warm failover, zero-server read-only published world snapshots                         |
| **Plain Flat Files (`FileJournal`, `.iroh-store/`, `IDBUNDLE`)** | `BlobStorePort`, `WorldStorePort` staging       | OS `fsync`/`fdatasync` crash-only append or immutable content-addressed file              | Seq W unbatched: `5.18 ms` median (`scale.md`, 193/s); batched: `0.05–0.5 ms`/event `[Speculation]`; Blob R: NVMe wire speed | **100% Native Offline**                                                                       | **\$0 cloud** (local disk); zero overhead                                                                                                    | **Trivial**                                                  | **Gold Standard** (zero daemon, sneakernet)                            | Immutable media/WASM blobs + Bao outboards, high-rate telemetry WAL staging, `IDBUNDLE` sneakernet exports, ephemeral scratch |

---

## 2. Graph Databases, Graph Tech & GraphBLAS (`IDEA-0442`, `#10236`)

### 2.1 Survey of Graph Storage, Query, Datalog, CRDT & Linear-Algebra Engines

Every external technology below was live-checked on `2026-12-02` for maintenance status, language, and license compatibility with ID's local-first + multi-tenant hosting requirements:

| Engine / Family                                     | Representative System (Live Verified `2026-12-02`)                                                                                                                                                  | Model & Query Surface                                                                                                                                                                        | License & Health                                                                                                  | Fit / Mismatch with ID's Signed-Assertion Graph                                                                                                                                                                                                                                                                                   |
| --------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **ID Native Signed Triples + `redb` Index**         | `id-core/src/graph/{record.rs,query.rs,navigation.rs}` + `id-store/src/graph_index.rs`                                                                                                              | Canonical CBOR signed triples `(EnvelopeId, triple_idx)`; SPO/POS/OSP rebuildable tables; `MAX_PATTERNS = 8`; XOR-BLAKE3 verify                                                              | **In-repo (Owned)**                                                                                               | **Authoritative Core.** Preserves cryptographic provenance, parallel edges, per-graph visibility, and deterministic cursors.                                                                                                                                                                                                      |
| **Native Property Graph DB (Server)**               | **Neo4j** (`neo4j/neo4j`, Java, `17.5k★`)                                                                                                                                                           | Labeled Property Graph (Cypher / GQL)                                                                                                                                                        | **GPL-3.0** (Community) / Commercial                                                                              | **Reject as core.** JVM server footprint violates local-first P2P; mutable properties conflict with immutable signed assertions; GPL-3.0/licensing friction.                                                                                                                                                                      |
| **Native Property Graph (Embedded)**                | **KuzuDB** (`kuzudb/kuzu`, C++, `4.0k★`, `v0.11.3`)                                                                                                                                                 | Columnar CSR Property Graph + Cypher + vector/FTS                                                                                                                                            | MIT — **ARCHIVED `2025-10-10`**                                                                                   | **Reject.** Upstream archived! (Community forks like LadybugDB exist but lack maturity; C++ FFI + separate mutable storage violates `IDEA-0014`.)                                                                                                                                                                                 |
| **Native Property Graph (GraphBLAS-backed)**        | **FalkorDB** (`FalkorDB/FalkorDB`, Rust+C, `10.5k★`, `v6.2.1`; `falkordb v0.11.4` MIT client)                                                                                                       | OpenCypher compiled to SuiteSparse:GraphBLAS sparse matrix algebra (Redis/Valkey module)                                                                                                     | **SSPL-1.0 / AGPL-3.0-only**                                                                                      | **Reject as embedded core (license + Redis/Valkey server coupling).** Valuable _architectural proof_ that GraphBLAS semirings can execute multi-hop property graph traversals at memory-bandwidth speeds.                                                                                                                         |
| **Multi-Model Rust Doc+Graph**                      | **SurrealDB** (`surrealdb/surrealdb`, Rust, `33.3k★`, `v4.0.1`)                                                                                                                                     | SurrealQL (`RELATE`), documents + graph + vector                                                                                                                                             | **BSL 1.1** (no Database Service until `2030-01-01`)                                                              | **Reject.** BSL 1.1 blocks hosted multi-tenant ID platforms; monolithic multi-model runtime violates ID's separate-ports invariant (`IDEA-0014`).                                                                                                                                                                                 |
| **Embedded Rust RDF / Triple Store**                | **Oxigraph** (`oxigraph/oxigraph`, Rust, `2.0k★`, `v0.5.13`)                                                                                                                                        | RDF 1.1/1.2 quads + full SPARQL 1.1/1.2 over RocksDB/mem                                                                                                                                     | **Apache-2.0** (Active)                                                                                           | **Optional Interop Export/View Adapter Only.** Good fit ONLY if an external semantic-web consumer triggers `#10236` SPARQL interop; ID's own `GraphIndex` already stores SPO/POS/OSP without RocksDB C++ build overhead or IRI-coercion hazards (`graph.md:29`).                                                                  |
| **SQL/PGQ (`IDEA-0003`, `#5909`)**                  | ISO/IEC 9075-16:2023 SQL/PGQ (DuckDB PGQ / Postgres extensions / ID compiler)                                                                                                                       | Property Graph Queries over relational/triple views (`GRAPH_TABLE ... MATCH`)                                                                                                                | Open ISO Standard                                                                                                 | **Adopt as Capability-Bounded Query Surface** (not a separate database!). Compile bounded `MATCH` patterns to ID's `GraphIndex` / SQLite / Parquet views while preserving `(EnvelopeId, triple_idx)` edge identity (`IDEA-0003`).                                                                                                 |
| **Datalog Engines**                                 | **Datafrog** (`rust-lang/datafrog v2.0.1`, Apache-2.0); **CozoDB** (`cozodb/cozo v0.7.6`, MPL-2.0, **idle since Dec 2024**, fork `cozo-ng`); **Soufflé** (`v2.5`, UPL-1.0, C++)                     | Stratified Datalog recursion, transitive closure, fixed-point evaluation                                                                                                                     | Datafrog: **Apache-2.0, tiny pure Rust**; Cozo upstream stale                                                     | **Adopt `Datafrog` in-process** for small bounded recursive deductions (capability delegation chains, writer-set algebra `IDEA-0008`, transitive group membership, cycle checks). Defer full standalone Datalog DBs (`#10236`).                                                                                                   |
| **Incremental Dataflow**                            | **Differential Dataflow** (`TimelyDataflow/differential-dataflow v0.26.1`, MIT, Rust, 600k dl)                                                                                                      | Incremental multiset maintenance with signed additions/retractions `(record, time, diff ∈ ℤ)`                                                                                                | **MIT** (Active)                                                                                                  | **Strong Optional Live-Query & Derived-View Accelerator** (central/community hubs). Directly solves retraction/revocation maintenance for live queries and multi-support edges (`research-graph.md:25`). Too memory-heavy for tiny local nodes — keep optional!                                                                   |
| **CRDT-Graph Hybrids**                              | **Loro** (`v1.19.1`, MIT, movable tree + rich text); **Automerge** (`v0.12.0`, MIT); **p2panda** (`v0.8.2`, already vendored in ID); **Willow** (`codeberg.org/worm-blossom/willow_rs`, Apache-2.0) | Operation/state CRDTs (Automerge/Loro), signed append logs (`p2panda`), 3D capability sync (`Willow`)                                                                                        | **Permissive (MIT/Apache-2.0)**                                                                                   | **Strict Layered Composition (per `graph.md` B14):** `p2panda` already powers ID's event chains (`id-store/src/chain.rs`); `Willow` evaluated in Track C for 3D OCAP sync; `Loro`/`Automerge` live **strictly inside signed event envelopes** for collaborative document/mind-map content convergence — NEVER as graph authority! |
| **GraphBLAS / Sparse Linear Algebra (`IDEA-0442`)** | **SuiteSparse:GraphBLAS** (`DrTimothyAldenDavis/GraphBLAS v10.5.3/10.5.4`, **Apache-2.0**, C11) + **LAGraph** (`v1.2.2`, **BSD-3-Clause**)                                                          | Sparse adjacency matrices ($A \in \mathbb{S}^{\lvert V \rvert \times \lvert V \rvert}$) over generalized semirings $(\oplus, \otimes)$ with hypersparse/CSR/CSC/bitmap storage & JIT kernels | **Upstream Apache-2.0 / BSD-3-Clause**; **WARNING: crates.io `graphblas_sparse_linear_algebra` is CC-BY-NC-4.0!** | **Optional Out-of-Band / Materialized Analytics Accelerator** for hubs with $10^6$–$10^9$ edges (PageRank, PPR recommendations, $k$-hop reachability, community detection, triangle count).                                                                                                                                       |

### 2.2 GraphBLAS Deep Dive & Semiring Mapping to ID Analytics (`IDEA-0442`)

GraphBLAS (IEEE/GraphBLAS C API Specification; Timothy A. Davis, _Algorithm 1000: SuiteSparse:GraphBLAS_, ACM TOMS 2019 `[Bibliographic reference; full text not fetched on VM]`; verified live repo `DrTimothyAldenDavis/GraphBLAS` `v10.5.4`, Apache-2.0) represents a directed typed graph as a set of sparse adjacency matrices $A_r \in \mathbb{S}^{|V| \times |V|}$ (one per relation/edge kind $r$, using compressed sparse row/column or hypersparse storage) and executes graph algorithms via generalized matrix-vector (`GrB_vxm`/`GrB_mxv`) and matrix-matrix (`GrB_mxm`) products over algebraic **semirings** $(\mathbb{S}, \oplus, \otimes)$:

| ID Graph Workload                                         | GraphBLAS Semiring $(\oplus, \otimes)$                         | Operation & LAGraph Primitive (Verified in `GraphBLAS/LAGraph/src/algorithm/`)                                                  | Why Linear Algebra Beats Pointer-Chasing at $10^6$–$10^9$ Edges                                                              |
| --------------------------------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| **BFS / $k$-hop Bounded Reachability**                    | Boolean $(\lor, \land)$ or `GxB_ANY_PAIR_BOOL`                 | Push-pull masked frontier $v^{(t+1)}\langle \neg \text{visited} \rangle = v^{(t)} \oplus.\otimes A$ (`LAGr_BreadthFirstSearch`) | Automatically switches sparse push $\leftrightarrow$ dense pull; SIMD + OpenMP parallelized; zero heap-chasing per edge.     |
| **Shortest / Lowest-Cost Paths (SSSP)**                   | Tropical $(\min, +)$ (`GrB_MIN_PLUS_SEMIRING_FP64`)            | Delta-stepping `LAGr_SingleSourceShortestPath`                                                                                  | Exact weighted trust/latency/reputation path bounds over large federated graphs.                                             |
| **Personalized PageRank & Recommendations (`IDEA-0384`)** | Real arithmetic $(+, \times)$ (`GrB_PLUS_TIMES_SEMIRING_FP64`) | Power iteration `LAGr_PageRank` / `LAGr_PageRankGAP` over authorized `reco_edges` + link graph                                  | Runs in milliseconds over $10^7$ edges; preserves arithmetic explainability (`IDEA-0384`) without opaque neural black boxes. |
| **Community Detection / Connected Components**            | Min-First / Semiring projections                               | `LAGr_ConnectedComponents` (`LG_CC_FastSV7`), `LAGr_TriangleCount`, `LAGr_Betweenness`                                          | Detects Sybil clusters, spam rings, topic neighborhoods, and disconnected subgraphs for hub sharding (`IDEA-0034`).          |
| **Multi-Hop Typed Relation Composition**                  | Typed Boolean / Count $(+, \times)$                            | $A_{\text{note}\to\text{tag}} \cdot A_{\text{tag}\to\text{board}}$ (`GrB_mxm`)                                                  | Replaces nested pointer loops in multi-hop joins (`#7612` / SQL-PGQ) with cache-blocked Gustavson/hash SpGEMM.               |

**Critical Rust Integration & Licensing Guardrail:**

- **DO NOT** depend on `code-sam/graphblas_sparse_linear_algebra` (`v0.63.1`) or `suitesparse_graphblas_sys` (`v0.4.4`): verified directly from their repository README lines 14–17, they are licensed under **CC-BY-NC-4.0 (Non-Commercial)** with a commercial-relicensing CLA!
- **Safe Path:** Build a minimal, Apache-2.0, Cargo-feature-gated `id-graph-blas` crate using `bindgen` directly against system/Nix `libgraphblas` (`DrTimothyAldenDavis/GraphBLAS`, Apache-2.0) and `liblagraph` (`GraphBLAS/LAGraph`, BSD-3-Clause) — following the lightweight pattern demonstrated by `nornir-mimir-graph` / `graphblas-sys` — and disable `~/.SuiteSparse` runtime C JIT compilation in sandboxed/read-only hub containers (using pre-compiled standard kernels) so the accelerator requires zero writable home directory!

### 2.3 Exact 3-Tier Architectural Boundary & Capability-Safe Masking

To preserve BOTH local-first simplicity (`redb`-only laptop) AND multi-billion-edge hub speed **without ever leaking an unauthorized edge**, ID enforces a strict three-tier boundary:

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ TIER 1: IN-PROCESS CORE (Always-On, Zero External Daemons, Pure Rust)       │
│  • Canonical signed CBOR records (id-core/src/graph/record.rs)               │
│  • NavGraph (#7612 navigation.rs) + Falcor-style Path-Set planner (§3)      │
│  • Bounded triple matcher (query.rs, MAX_PATTERNS=8)                         │
│  • Datafrog (v2.0.1) for small recursive delegation/writer-set closures     │
│  • Pure-Rust compact CSR subgraph for < 100k local visible edges             │
├──────────────────────────────────────────────────────────────────────────────┤
│ TIER 2: BEHIND STORE PORT ABSTRACTION (Pluggable Operator Backends)          │
│  • GraphIndex (SPO/POS/OSP rebuildable tables over redb / SQLite / D1 / PG) │
│  • LocationIndex + LocationPolicy (pre-query authorization gate)            │
│  • EventStoreBackend + NameCandidateStore + ReferenceIndex                  │
├──────────────────────────────────────────────────────────────────────────────┤
│ TIER 3: OPTIONAL OUT-OF-BAND / MATERIALIZED ACCELERATORS (Rebuildable Only) │
│  • GraphAcceleratorPort: SuiteSparse:GraphBLAS + LAGraph (10^6–10^9 edges)  │
│  • LiveQueryAcceleratorPort: Differential Dataflow (incremental delta views) │
│  • VectorAcceleratorPort: Atlas / DiskANN / exact scan (research-discovery) │
│  INVARIANT: Deleting Tier 3 NEVER loses truth; Tier 3 NEVER mints authority.│
└──────────────────────────────────────────────────────────────────────────────┘
```

#### Preserving Capability Filtering Inside GraphBLAS Accelerators (Zero Leakage Rule)

A naive global GraphBLAS matrix $A_{\text{global}}$ over all worlds violates `IDEA-0227`, `IDEA-0240`, and `IDEA-0161`: if a private edge $(u, v)$ sits inside $A_{\text{global}}$, then running PageRank or shortest-path on $A_{\text{global}}$ and filtering output vertices afterward **leaks hidden topology** (a visible vertex's PageRank score, distance, or community assignment changes when hidden edges mutate!).

**Mandatory Two-Mode Capability Safety Contract for `GraphAcceleratorPort`:**

1. **Strict Scope-Partitioned Matrices (Default for Confidential / Multi-Tenant Graphs):** Build one immutable sparse matrix snapshot $A_{S, e}$ **per `VisibilityScope` $S$ (e.g., public graph, one world/group scope, or one user's materialized writer-set view) at frontier/policy epoch $e$**. Only edges admitted by `LocationPolicy` / `ReadAuthority` for scope $S$ enter $A_{S, e}$. Hidden worlds are **physically absent** from the matrix — mathematically guaranteeing identical scores, distances, and counts regardless of hidden mutations (`IDEA-0161` paired-world fixture!).
2. **GraphBLAS Structural Masking for Composed Read Scopes ($S = S_1 \cup \dots \cup S_m$):** When a principal holds read grants over a small set of coarse scopes, either sum only the permitted scope matrices ($A_{\text{eff}} = \bigoplus_{i} A_{S_i, e}$) OR apply an explicit **edge-visibility mask matrix $M\_{\text{cap}}$** (via element-wise `GrB_eWiseMult` _before_ iterative algorithms like PageRank/CC, and GraphBLAS structural masks `GrB_mxv(..., M, ...)` at every hop of BFS/SSSP). **Rule:** Post-hoc vertex filtering of an unmasked global PageRank/CC run is **strictly forbidden** under any non-public visibility profile!
3. **Epoch Invalidation:** Every matrix snapshot binds `(scope_digest, content_frontier, policy_epoch)`. Any capability revocation increments `policy_epoch`, immediately invalidating cached matrices and refusing stale analytical queries until rebuilt or masked.

#### Measurement Plan ("Benchmarks or It Didn't Happen")

Before promoting `id-graph-blas` beyond experimental status, run a deterministic seeded benchmark harness (`pkgs/id/benches/graph_accel_bench.rs`) comparing **Pure-Rust CSR (`id-core`)** vs **SuiteSparse:GraphBLAS (`v10.5.x`)** on synthetic power-law (RMAT) ID graphs at $|E| \in \{10^5, 10^6, 10^7, 10^8\}$ edges (reporting median/p95 wall time, peak RSS, CSR build time, incremental rebuild time on 1% edge churn, and paired-world capability-mask equivalence):

- **Hypothesis `[Speculation]`:** Pure-Rust CSR wins or ties below $\sim 5 \times 10^5$ edges (avoiding FFI/marshal overhead and keeping single-binary simplicity for local-first nodes); SuiteSparse:GraphBLAS delivers $5\times$–$50\times$ speedups on multi-core hubs at $\ge 5 \times 10^6$ edges for PageRank, triangle count, and 3-hop SpGEMM joins.

---

## 3. The Rust Falcor Evaluation (`IDEA-0445` vs `IDEA-0015` `#7612`)

### 3.1 Netflix Falcor's JSON Graph Model (Verified Primary Spec)

Verified directly from `https://netflix.github.io/falcor/documentation/jsongraph.html` and `Netflix/falcor` (`10,570★`, Apache-2.0):

- **Virtual JSON Graph:** Models all remote graph data as one virtual JSON tree augmented with typed sentinel objects:
  - **Reference (`$ref`):** `{"$type": "ref", "value": ["todosById", "54"]}` — encodes arbitrary DAG/cyclic graph links inside JSON without duplicating target payloads; routers/clients dereference refs across hops.
  - **Atom (`$atom`):** `{"$type": "atom", "value": ..., "$expires": -60000, "$size": ...}` — wraps leaf values with cache metadata (TTL expiry, byte size for LRU eviction, timestamps).
  - **Error (`$error`):** `{"$type": "error", "value": {...}}` — carries per-path failures inside partial responses without aborting sibling paths.
- **Path Sets:** Compact batch expressions combining literal keys, key sets `["name", "title"]`, and inclusive integer ranges `{"from": 0, "to": 9}` (e.g., `["worlds", "chess", "matches", {"from": 0, "to": 9}, ["players", "outcome"]]`).
- **Three Uniform DataSource Operations:** `get(pathSets)`, `set(jsonGraphEnvelope)`, `call(functionPath, args, refSuffixes, thisPaths)`.
- **Client-Side Normalized Model Cache:** Flattens responses into a single local JSON Graph cache, automatically **deduplicating aliases** (two paths resolving to the same `$ref` share one canonical cached entity), **coalescing concurrent UI requests** within a scheduler tick into minimal missing path-set diffs, and **batching** network fetches into one round trip.

### 3.2 Empirical Audit of Rust Falcor Implementations (`2026-12-02` Live Check)

To avoid inventing or hallucinating a crate, we exhaustively queried both **crates.io** and **GitHub** on `2026-12-02`:

| Query / Source                                                   | Live Observed Result (`2026-12-02`)                                                                                      | Assessment                                                                                                                              |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------- |
| `crates.io/api/v1/crates?q=falcor`                               | 4 crates: `falcorn-{proto,core,cli,sdk}` `v0.1.0` (`AllDotPy/Falcorn`)                                                   | **Unrelated** — WSGI/ASGI HTTP server, zero relation to Netflix Falcor.                                                                 |
| `crates.io/api/v1/crates?q=json-graph`                           | **0 crates**                                                                                                             | None exist.                                                                                                                             |
| `crates.io/api/v1/crates?q=jsongraph`                            | 1 crate: `jsongraph v0.1.0` (`justinlubin/jsongraph-rs`, 508 dl)                                                         | **Unrelated** — implements the static JSON Graph Format (JGF) serialization spec, NOT Netflix Falcor JSON Graph / path-sets / cache.    |
| `crates.io/api/v1/crates?q=falcor-rs` / `pathset`                | **0 relevant crates**                                                                                                    | None exist.                                                                                                                             |
| `gh api search/repositories?q=falcor+language:rust`              | **0 repositories** (`total_count = 0`)                                                                                   | No public Rust Falcor repository exists on GitHub.                                                                                      |
| `Netflix/falcor` & `Netflix/falcor-router`                       | `Netflix/falcor` (JS, Apache-2.0, `10.5k★`, last touch `2025-08-28`, v2.x); `falcor-router` (JS, last push `2023-03-24`) | **Effectively dormant JS-only upstream**; no Rust port, no schema/types, no cryptographic provenance or capability filtering.           |
| **Disambiguation:** `FalkorDB/FalkorDB` & `FalkorDB/falkordb-rs` | `FalkorDB` (`10.5k★`, Rust+C, SSPL-1.0/AGPL-3.0, `v6.2.1`); `falkordb v0.11.4` (MIT, 93k dl)                             | **Phonetic twin — NOT Netflix Falcor!** FalkorDB is the GraphBLAS-backed RedisGraph successor (OpenCypher DB), evaluated in §2.1 above. |

### 3.3 Verdict: Adopt vs Adapt vs Clean-Room Implement for `IDEA-0015` (`#7612`)

- **Adopt existing Rust crate?** **Impossible** — none exists.
- **Adapt / port `Netflix/falcor` JS verbatim?** **Rejected** — Falcor's untyped JS prototype has no cryptographic provenance (`(EnvelopeId, triple_idx)`), no visibility/existence-privacy rules, unbounded range expansion risks, and conflates read `$ref` traversal with ambient RPC (`call`/`set`) that bypasses ID's signed command/capability pipeline.
- **Clean-Room Implement Falcor-Style Path-Set Navigation in Rust (`RECOMMENDED`):** Build a crisp, ~800–1,500 LOC pure-Rust module `pkgs/id/crates/id-core/src/graph/path_set.rs` (plus an authority-scoped client/host cache `id-store/src/path_cache.rs`) that **compiles typed Falcor-style Path Sets directly onto ID's already-shipped `id-core/src/graph/navigation.rs` (`#7612`) and `query.rs` (`MAX_PATTERNS = 8`)**!

### 3.4 Concrete ID Path-Set Contract (Capability-Scoped & Live-Invalidated)

1. **Typed Path-Set Grammar (Bounded at Parse Time):**
   ```text
   PathSet    := "[" Segment ("," Segment)* "]"   // max depth MAX_PATH_DEPTH = 8
   Segment    := Field(String)
               | KeySet(Vec<String>)              // max card MAX_KEYSET = 64
               | Edge { kind: EdgeKind, dir: Out|In }
               | Range { from: u32, to: u32 }     // max span MAX_RANGE_SPAN = 100
               | Cursor { token: NavCursor, limit: u16 }
   ```
   Every path set lowers into a bounded plan over `NavGraph` (`navigation.rs`) / `GraphIndex` (`graph_index.rs`) enforcing caller + operator ceilings: `(max_derefs, max_nodes_visited, max_bytes_returned, max_plan_steps)`.
2. **ID Provenance-Carrying JSON Graph Envelope (`id.path-response/v1`):**
   - `$ref`: `{"$type": "id/ref", "logical_id": "<id>", "pinned_envelope"?: "<hex>", "hop_remaining": u8}` — **CRITICAL DIFFERENCE FROM NETFLIX FALCOR:** a `$ref` at the boundary **NEVER triggers an ambient remote network fetch** (`book/research/graph.md:23`)! Callers explicitly opt into local-only deref or bounded authorized federated fetch.
   - `$atom`: `{"$type": "id/atom", "value": <cbor/json>, "assertion": ["<envelope_id>", u32], "schema_v": u32, "frontier": "<hex>", "policy_epoch": u64}`.
   - `$error`: `{"$type": "id/error", "code": "not_found" | "budget_exceeded" | "truncated" | "unsupported"}` — under `navigation.rs` invariant 6, **an unauthorized node returns `not_found` identically to an unknown node** (existence privacy!).
3. **Writes (`set`/`call`) Stay Out of Read Path-Sets:** Unlike JS Falcor, `PathSet` is **read-only**. Mutations and hosted actions go exclusively through ID's signed command / capability envelope pipeline (`#10192`) with expected base revision and idempotent `OperationEnvelope` request IDs (`id-core/src/port.rs:153`).
4. **Authority-Scoped Caching, Batching & Live Invalidation:**
   - **Cache Key:** `(principal_id, policy_epoch, content_frontier, canonical_path)`. Separate principals or policy epochs NEVER share cache slots (eliminating cross-user negative-hit and metadata leaks!).
   - **Request Coalescing:** UI widgets (e.g., Default `id` Layout View panes: Graph Explorer, Sidebar Recs, Stream, Activity) enqueue `PathSet`s into a host `PathBatcher` (flush window 4–16 ms or frame boundary), which computes the set-difference against the local normalized cache and issues **one** batched request over local `redb` or QUIC/HTTP.
   - **Live Invalidation:** Subscribes to `id-store/src/stream_subscribe.rs` (local) or NATS JetStream subjects `id.v1.graph.<graph_id>.invalidate` (hub). Any mutation touching `(logical_id, edge_kind)` evicts affected normalized entity keys; any permission/group revocation increments `policy_epoch`, atomically dropping the entire affected principal's cache view.

---

## 4. Generic Blob Object Model (`IDEA-0450`)

### 4.1 Unifying Existing Primitives into a First-Class Graph `BlobObject`

ID already has four strong but fragmented pieces on `main`:

- `id-store/src/media.rs`: `media.put` world events carrying `MediaRef` (BLAKE3, length, MIME, dims/duration, `MAX_MEDIA_BYTES = 256 MiB`, `GC_GRACE_MS = 30d`). On current `main`, `MediaStream::push_frame` (`media.rs:456-484`, initialized with `self.ceiling = MAX_MEDIA_BYTES` and tightenable via `with_ceiling()` at `media.rs:406, 417-422`) **already enforces** checked pre-growth aggregate ceilings via `checked_add` before `self.buffered.extend_from_slice(frame)` (landed in commits `832ec8f9` & `0628e689`, with unit coverage at `media.rs:741-863`, resolving Phase 0 `IDEA-0068`). By contrast, `pkgs/id/book/research/research-media.md:11` is stale (pinned to older commit `7310a957`) and needs a DOC-01 book correction; the only narrow remaining semantic question at `media.rs:466-477` is whether `Err(StreamError::Media(MediaError::Oversize { .. }))` should retain its current non-terminal behavior (leaving `self.end == None` and previously buffered bytes intact until the caller invokes `finish_discarded` or `finish_artifact`) or immediately auto-abort and release `self.buffered`.
- `id-store/src/content_store.rs`: `ContentStore::ingest` verified streaming into `iroh-blobs` (`raw-blake3-256`, `DEFAULT_MAX_OBJECT_BYTES = 1 GiB`).
- `id-store/src/bucket_locator.rs`: separation of canonical `ContentId` vs tenant-opaque encrypted `Locator` (`LocatorBook`).
- `id-store/src/graph_gc.rs` & `id-store/src/reference_generation.rs`: fenced reference-index GC (`Fence(ref_gen, del_gen)`) and never-reused physical generations (`Live(g) -> Tombstoned(g)`, explicit `g+1` resurrection).

**The Gap (`IDEA-0450`):** Today, binary assets are split across `document.put`, `media.put`, raw `iroh-blobs` file tags, and ad-hoc WASM module paths (`modules/<blake3>.wasm`). Apps, user-supplied tilesets/sprites (Track F), video streams, PDFs, Parquet cold shards, and journal snapshots need **one generic graph-level `BlobObject`** so the graph tracks lineage, provenance, captions, thumbnails, and garbage collection **without ever ingesting raw binary payloads into the graph triple store** (events remain strictly capped at 64 KiB).

### 4.2 Formal `BlobObject` Schema (`id.blob/v1`) & Lineage Predicates

A `BlobObject` is a standard canonical CBOR signed graph record (`id-core/src/graph/record.rs`, ~250–1,024 bytes):

```rust
// Conceptual canonical CBOR schema for id.blob/v1 (signed Envelope; ZERO payload bytes)
struct BlobObjectV1 {
    schema: "id.blob/v1",
    logical_id: LogicalObjectId,          // stable identity across versions
    content_id: ContentId,                // raw-blake3-256 root hash (32 bytes)
    bao_chunk_log: u8,                    // 4 => 16 KiB chunk groups (matches iroh-blobs IROH_BLOCK_SIZE)
    byte_len: u64,                        // exact verified payload length
    media_type: String,                   // IANA MIME (e.g. "image/png", "video/mp4", "application/vnd.apache.parquet")
    encryption: BlobEncryptionProfile,    // Plaintext | KeyedTenantAead { key_epoch } | GroupE2ee { group_epoch }
    residency_scope: ResidencyScope,      // IDEA-0020 / id-core/src/residency.rs
    metadata: Option<BlobMetadata>,       // optional typed: { width, height, duration_ms, codec, sprite_grid, sha256_export? }
}
```

**Typed Graph Lineage Predicates** (registered under `id-core/src/graph/version.rs` `RELATION_NAME_TAG = 1`):

| Predicate         | Direction                     | Semantics & Admission Rule                                                                                                                                                                           |
| ----------------- | ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id/succeeds`     | `blob_v1 -> blob_v2`          | Same `logical_id`, compatible `media_type`/schema, acyclic DAG (`version.rs`). Preserves concurrent branches; head chosen only by explicit owner selection.                                          |
| `id/derives-from` | `derived_blob -> source_blob` | Cross-format or computed derivative (transcoded video, resized sprite sheet, OCR text, Parquet compaction, vector embedding). Carries `(transform_recipe_id, transform_version, producer_revision)`. |
| `id/thumbnail-of` | `preview_blob -> source_blob` | Bounded visual preview; **inherits source read authority + tighter decode ceiling** (`research-media.md:30`). Transcoding NEVER relaxes access!                                                      |
| `id/caption-for`  | `caption_obj -> source_blob`  | Timed WebVTT cues, transcripts, or alt-text (`research-media.md:31`). Independent authorship and visibility; can be read even when binary blob is offline/unfetched.                                 |

### 4.3 Content Addressing & Bao Verified Streaming

Verified directly from `n0-computer/iroh-blobs/src/store/mod.rs:18` and `n0-computer/bao-tree/README.md`:

- `iroh-blobs` uses **`IROH_BLOCK_SIZE = BlockSize::from_chunk_log(4)`** ($2^4 \times 1024 = \mathbf{16\text{ KiB}}$ chunk groups, 16 BLAKE3 1 KiB chunks per leaf).
- **Verified Partial Range Pulls:** Clients request arbitrary non-overlapping byte ranges (e.g., `[0..1000, 5000..6000]` for a video seek, Parquet footer, or SQLite HTTP-VFS page) in a single QUIC stream; worst-case proof overhead is **~2 chunk groups (32 KiB) per range**, and every chunk is cryptographically verified against `content_id` **before writing to disk or rendering**.
- **Outboard Storage:** Bao Merkle trees live in compact outboard files (for a 1 GiB blob with 16 KiB chunk groups, the outboard tree is $\approx 4\text{ MiB}$, only $0.4\%$ overhead!). Post-order outboards (`bao-tree`) additionally support append-only streaming blobs.
- **Note on `#18039`:** `pkgs/id` currently pins `iroh-blobs 0.103.1` because `iroh-docs 0.101.0` blocks bumping to `0.105.0`; `BlobObject` depends strictly on `raw-blake3-256` + `bao_chunk_log = 4`, remaining completely invariant across `iroh-blobs` crate upgrades!

### 4.4 Cross-World Deduplication vs Privacy & Convergent Encryption

Plaintext global content-hash deduplication across mutually untrusted worlds creates a classic **Confirmation-of-a-File (COAF) oracle** and chosen-plaintext side-channel: if Malloy uploads candidate file $M$ and observes instant dedup (zero upload bytes or latency drop), Malloy learns whether Alice already stored $M$! Furthermore, **unkeyed Convergent Encryption** ($K = H(M)$, $C = \text{Enc}_K(M)$) is vulnerable to offline dictionary/brute-force confirmation attacks on predictable or low-entropy files (Bellare, Keelveedhi, & Ristenpart, _Message-Locked Encryption and Secure Deduplication_, EUROCRYPT 2013 `[Bibliographic reference; full text not fetched on VM]`).

**Three-Tier Deduplication Policy (Building on `id-store/src/bucket_locator.rs` & `#9935`):**

| Scope / Trust Boundary                                 | Deduplication Policy                                                                                                       | Encryption & Locator Rule                                                                                                                                                                                | Privacy Guarantee                                                                                                                                                   |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Single-User Local Node (Local-First P2P)**        | **Full cross-world BLAKE3 dedup** across the user's own worlds                                                             | Local plaintext `iroh-blobs` (optionally OS/disk encrypted at rest)                                                                                                                                      | Single trust domain — zero cross-tenant oracle; maximizes local laptop/phone storage efficiency.                                                                    |
| **2. Multi-Tenant Shared Hub / R2 / S3 Bucket**        | **Strictly per-`(tenant, jurisdiction)` partition dedup ONLY** (NEVER cross-tenant, NEVER cross-jurisdiction per `#9935`!) | **`id-store/src/bucket_locator.rs`:** `Locator = KDF(tenant_bucket_key, ContentId, gen_g)` + per-object AEAD (key derived from tenant/world key + random nonce, or keyed MLE inside single tenant only). | Zero cross-tenant COAF leak; co-tenants only ever see unrelated ciphertext locators; satisfies `#9935` jurisdiction fences.                                         |
| **3. Public Immutable Assets (`AccessClass::Public`)** | **Global hub/CDN plaintext dedup** (opt-in!)                                                                               | Plaintext `raw-blake3-256` in dedicated public partition (`public-assets` bucket)                                                                                                                        | Explicitly public shared assets (default game sprites, standard Roc libraries, public maps) deduplicate globally across thousands of worlds with zero privacy risk. |

### 4.5 Safe Garbage Collection of Unreferenced Blobs

Naive reference counting fails catastrophically under concurrent uploads, multi-writer forks, and distributed object storage (TOCTOU mark-vs-add races and delayed delete-vs-resurrection races). ID already implements the two core state machines (`id-store/src/graph_gc.rs` and `id-store/src/reference_generation.rs`, both currently with `PHYSICAL_DELETION_ENABLED = false` pending full wiring). Track B unifies them into the **Blob GC Protocol**:

1. **Complete Reachability Root Set (Within One Jurisdiction Partition):**
   A `content_id` is **LIVE** if ANY of the following holds:
   - Referenced by any admitted `BlobObject`, `media.put`, `document.put`, or `journal.checkpoint` in the partition's graph;
   - Referenced by any event in the `EventStore` **waiting pool** (not yet causally applied — preventing premature GC of out-of-order arrivals!);
   - Protected by an active **`RetentionPin`** (explicit user pin, legal/audit hold, active backup export, or active world session);
   - Protected by an unexpired **`ReferenceIntent` upload lease** (Jini-style TTL lease acquired before uploading bytes, preventing GC from sweeping in-flight uploads before their referencing graph record commits!).
2. **Two-Phase Fenced Sweep + Never-Reused Physical Keys (`reference_generation.rs`):**
   - **Phase 1 (Atomic Fence):** Collector verifies `(refs == 0 && intents == 0 && active_pins == 0)` and atomically CAS-transitions `Live(g) -> Tombstoned(g, fenced_at_tick)` against `Fence(ref_gen, del_gen)`. Any concurrent `add_reference` or `create_intent` advances `ref_gen`, aborting the fence cleanly!
   - **Phase 2 (Grace Period):** Blob remains unreferenceable for `GC_GRACE_MS` (default `30 days` per `media.rs:51`, configurable per storage tier — e.g., `24h` for ephemeral caches, `30d` for durable user blobs).
   - **Phase 3 (Explicit Resurrection Safe Against Delayed Deletes):** If the same `content_id` is re-uploaded during or after `Tombstoned(g)`, the allocator MUST allocate **`g + 1`** with a **strictly distinct `PhysicalKey(locator, g+1)`** (`reference_generation.rs:20-26`). When Phase 4 later issues `DeleteObject(PhysicalKey(locator, g))`, it can **never** clobber `g + 1` even without S3 conditional-delete APIs!
3. **Residency & Local-Only Invariant (`IDEA-0020`, `#9935`):** GC is **local store maintenance** (never a replicated event that resurrects bytes on replay, per `media.rs:23`), scoped strictly within each `(tenant, jurisdiction)` partition. Federated delete requests (`#2091` / `IDEA-0195`) drop references/tombstones per server policy, letting local fenced GC reclaim bytes safely.

### 4.6 Peer Replication & Tiered Delivery

- **Local-First P2P (Laptop ↔ Friend via Iroh Ticket):** `BlobObject` metadata syncs automatically via the graph event stream; payload bytes fetch lazily on demand over `iroh-blobs` Bao verified streaming (`IROH_BLOCK_SIZE = 16 KiB`), supporting partial ranges (video seek, image headers, tileset slicing) and multi-source swarm scheduling (`#2261`, open PR `#18351`) + partial-holder re-serving under budget (`#2262`).
- **Heavy-Use Hub Tiering:** Hot blobs sit on local NVMe LRU cache; cold/large blobs tier to S3/R2 (`ObjectBucketPort`, \$15/TB-mo, \$0 egress on R2). Hub serves authorized range requests through `blob_gate.rs` (verifying current read capability + residency fence before streaming or minting short-lived single-object capability-scoped edge redirects — never exposing raw bucket keys!).

---

## 5. Graph-Native App Journals (`IDEA-0449`)

### 5.1 Replacing Ad-Hoc JSON/JSONL Logs with Graph-Native Linked Lists / Hash-DAGs

Today, `id-worlds/src/world_store.rs` persists world state in a flat fsynced file `<dir>/journal.jsonl`, and apps that want custom persistence write ad-hoc JSON/JSONL logs. Flat JSONL logs cannot be partially replicated through ID's graph sync, cannot participate in graph queries/backlinks, cannot compose with `IDEA-0005` writer-set views, and cannot carry cryptographic lineage across hosts without bespoke wire protocols.

The **Graph-Native App Journal (`id.journal/v1`)** models an app journal as a **linked list (single-writer) or causal hash-DAG (multi-writer) of canonical CBOR signed graph records** (`id-core/src/graph/record.rs`), scoped cleanly by four orthogonal dimensions:

- **`WorldRun(world_id, run_id)`** — deterministic world execution / game match log;
- **`User(account_id, app_id)`** — per-user private app state across devices (e.g., personal settings, saved solitaire stats);
- **`Session(session_id)`** — bounded interactive session log (bridging `session.checkpoint` in `id-store/src/session_checkpoint.rs`);
- **`Composite(world_id, user_id, session_id)`** — per-user sub-journal inside a shared world (e.g., private player hand / personal annotations).

### 5.2 Formal Reader Contract: `starting_id`, Optional `latest_id` & Verified Checkpoint Attestations

A journal is identified by its **genesis record's `EnvelopeId`**, called `starting_id`:

```rust
// Conceptual canonical CBOR schema for id.journal/v1 records
struct JournalGenesis {            // EnvelopeId == starting_id == JournalId
    schema: "id.journal.genesis/v1",
    scope: JournalScope,           // WorldRun | User | Session | Composite
    mode: JournalMode,             // StrictChain (single-writer) | CausalDag (multi-writer)
    app_module_hash: ContentId,    // pinned Roc/WASM module digest (Track G reproducibility!)
    initial_writer_set: WriterSetSpec, // explicit authorized VerifyingKeys or WriterSetId
    checkpoint_policy: CheckpointPolicy, // max_entries K (e.g. 256), quorum_m_of_n
}

struct JournalEntry {
    schema: "id.journal.entry/v1",
    journal_id: EnvelopeId,        // ALWAYS binds back to starting_id!
    seq: u64,                      // strictly monotonic per-author (StrictChain: global seq)
    prev: Vec<EnvelopeId>,         // len == 1 in StrictChain; 1..=32 causal tips in CausalDag
    skip_prev: Option<(u64, EnvelopeId)>, // power-of-2 skip link (seq - 2^k) for O(log N) bisection!
    writer_set_epoch: u64,         // binds effective writer set at this seq
    payload: JournalPayload,       // InlineCbor (<= 48 KiB) | BlobRef(BlobObjectId)
}

struct JournalCheckpoint {
    schema: "id.journal.checkpoint/v1",
    journal_id: EnvelopeId,        // binds starting_id
    checkpoint_seq: u64,           // entry seq covered
    entry_id: EnvelopeId,          // exact JournalEntry EnvelopeId at checkpoint_seq
    prev_checkpoint_id: Option<EnvelopeId>, // chains checkpoints back to genesis!
    chain_acc_hash: [u8; 32],      // running BLAKE3(prev_acc || entry_id)
    state_snapshot: Option<BlobObjectId>,   // serialized app snapshot blob (plaza_snapshot)
    witness_sigs: Vec<AttestationSig>,      // author sig + optional witness quorum
}
```

#### How `latest_id` Avoids $O(N)$ Full-Chain Re-Validation Safely

1. **Inputs to Reader:** `(starting_id: EnvelopeId, latest_id: Option<EnvelopeId>, trust_policy: CheckpointTrustPolicy)`.
2. **Without `latest_id` (Cold / Audit Mode):** Walk from `starting_id` forward over authorized entries (verifying every Ed25519 signature, `journal_id`, `seq`, `prev`, and writer-set transition) — $O(N)$ verification, 100% trustless.
3. **With `latest_id` (Fast-Resume Mode — $O(K)$ instead of $O(N)$):**
   - **Case A (Locally Cached High-Water Mark):** The node already verified prefix `[starting_id .. local_verified_id]` earlier and persisted `(starting_id, local_verified_id, acc_hash, state_snapshot)` in local `redb`. On resume, it verifies only the new tail `(local_verified_id .. latest_id]`!
   - **Case B (Fresh Reader Bootstrapping at `latest_id`):** The reader fetches `starting_id` (genesis — establishing the pinned `app_module_hash`, `initial_writer_set`, and `checkpoint_policy`), fetches the nearest `JournalCheckpoint` $C$ at or preceding `latest_id`, verifies:
     1. $C.\text{journal\_id} == \text{starting\_id}$;
     2. $C$'s signature(s) satisfy `checkpoint_policy` (authorized writer or $m$-of-$n$ witness quorum under an unbroken checkpoint chain `prev_checkpoint_id` — or explicitly marked `SnapshotTrusted` vs `FullChainVerified` in UI/audit receipts, matching `federation.md:63-70`!);
     3. $C.\text{state\_snapshot}$ verifies against its `BlobObject` BLAKE3 hash;
     4. Every entry on the short tail `(C.entry_id .. latest_id]` ($< K$ entries, e.g. $\le 256$) passes full signature + hash-chain validation.
   - **Time-Travel Debugging (`IDEA-0456`):** Power-of-2 `skip_prev` links + `JournalCheckpoint` snapshots let developers bisect a 1,000,000-entry journal in $O(\log N)$ hops and replay deterministically from the nearest preceding checkpoint!

### 5.3 Solving the Predecessor-Claim Forgery Problem Rigorously

**The Attack (Under Accept-All Ingest `IDEA-0005`):**
Because ID's storage layer accepts all well-formed signed records without rejecting unknown authors at ingest, **any attacker $M$ can create and publish a syntactically valid graph object $E\_{\text{evil}}$ declaring `journal_id = J, seq = k + 1, prev = [X]`** (pointing at legitimate entry $X$ at `seq = k`). A naive reader that queries the graph index for `(?next, id/prev, X)` sees both $E_{\text{real}}$ and $E_{\text{evil}}$ — or worse, follows $E_{\text{evil}}$ if $E_{\text{real}}$ hasn't arrived yet!

**Rigorous 4-Layer Cryptographic Solution (Combined Defense):**

| Layer                                                                             | Mechanism                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | What Attack It Defeats                                                                                                                                                                                                                   | What Attack Remains Without Next Layer                                                                                                                                      |
| --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Canonical Strict Signature**                                                 | Ed25519 `verify_strict` (`id-store/src/chain.rs:14`) over domain-separated canonical CBOR `("id.journal.entry/v1", journal_id, seq, prev, writer_set_epoch, payload_hash)`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Forging an entry claiming to be from legitimate author $A$, or tampering with `prev`/`seq`/payload in transit.                                                                                                                           | Attacker $M$ can still sign $E_{\text{evil}}$ with **$M$'s own valid key** pointing `prev = X`!                                                                             |
| **2. Writer-Set / Single-Writer Capability Chain (`IDEA-0008`, `delegation.rs`)** | `starting_id` genesis commits `initial_writer_set` (a single `VerifyingKey` for `StrictChain`, or signed `WriterSet` + in-chain `journal.writer_add`/`writer_revoke` delegation records). A reader admits candidate entry $E$ **iff `E.signer ∈ effective_writer_set(seq)`** (derived deterministically from genesis/checkpoint!).                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | **COMPLETELY DEFEATS EXTERNAL PREDECESSOR FORGERY!** $M \notin \text{WriterSet}(k+1)$, so $E_{\text{evil}}$ is deterministically invisible to the journal fold (even though the accept-all store still holds $E_{\text{evil}}$ on disk). | Compromised or buggy **authorized writer** $A \in \text{WriterSet}$ signing two conflicting entries $E_a \ne E_b$ with the same `(A, seq = k+1, prev = X)` (equivocation!). |
| **3. Hash-Chaining + Deterministic Fork / Equivocation Rules**                    | **In `StrictChain` mode:** two distinct valid entries by the authorized writer at `(seq, prev = X)` form a cryptographic **`ForkProof(E_a, E_b)`** (reusing `id-store/src/store_traits.rs` & `IDEA-0126`). The applied prefix **freezes cleanly at `X`**, surfaces `JournalStatus::Forked { fork_point: X, proof }`, and refuses silent wall-clock LWW selection! Recovery requires explicit owner device revocation + signed `journal.resolve_fork` referencing the chosen branch. **In `CausalDag` mode:** concurrent entries by _different_ authorized writers $A \ne B$ sharing `prev = X` are valid concurrent branches (ordered deterministically by `(causal_depth, BLAKE3(EnvelopeId))` or merged by a later `prev = [E_a, E_b]` entry), while same-author same-seq remains a hard equivocation freeze! | **Defeats silent split-brain & equivocation attacks** by compromised authorized writers or misconfigured multi-device clones.                                                                                                            | Compromised writer fabricating a fake checkpoint skipping valid history (`latest_id` splice attack).                                                                        |
| **4. Chained & Optional Quorum Checkpoint Attestations**                          | Every `JournalCheckpoint` chains `prev_checkpoint_id`, binds `starting_id` + `chain_acc_hash`, and optionally requires $m$-of-$n$ witness/participant signatures (per `#2039` / `federation.md:63-70`) for contested/multi-player journals. Readers additionally pin their locally observed `(starting_id, high_water_seq, entry_id)` (CONIKS-style monotonicity `IDEA-0120`) so a malicious hub cannot roll a reader backward!                                                                                                                                                                                                                                                                                                                                                                                 | **Defeats history truncation, cross-journal checkpoint splicing, and hub rollback attacks.**                                                                                                                                             | — (Residual risk limited to $>m$-of-$n$ collusion, detectable via full $O(N)$ audit from `starting_id`.)                                                                    |

**Indexed Lookup Performance Without Forgery Amplification (DoS Guard):**
Under accept-all ingest, an attacker could spam 100,000 unauthorized `prev = X` entries to slow down a reader scanning `OSP(prev = X)`. **Mitigation:** `GraphIndex` (`id-store/src/graph_index.rs`) indexes journal successor pointers keyed by **`(journal_id, signer_key, prev_id, seq)`**! A reader queries ONLY the exact prefix `(journal_id, w, X)` for $w \in \text{effective\_writer\_set}$, achieving **`O(|WriterSet|)` lookup time completely immune to unauthorized predecessor spam**!

### 5.4 Honest Flat-File Exceptions & Batch-Ingest Bridge

Graph-native journals are the right default for 95% of ID apps (board games, notes, settings, chats, turn-based & moderate-rate worlds), **but flat files genuinely beat graph-native journals in four specific workloads** — pretending otherwise would break heavy-use performance targets:

| Workload Where Flat Files Win                                    | Quantitative Threshold & Reason                                                                                                                                                                                                                                         | Required Bridge to Graph-Native World                                                                                                                                                                                                                                                                 |
| ---------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. High-Frequency Simulation / Input / Raw Telemetry Capture** | **> 1,000–10,000 events/sec** or **< 1 ms per-tick latency budget** (e.g., 120 Hz Kitty/Bevy physics inputs, sensor streams). Per-event Ed25519 signing (~30–60 µs `[Speculation]`) + canonical CBOR + 3× B-tree triple indexing saturates CPU and write amplification. | Write raw frames to a local flat-file ring / MAC-authenticated ephemeral stream (`id-store/src/session_checkpoint.rs`); every $N$ frames (e.g. 256) or 2 s, seal the segment into a compressed `BlobObject` and append **ONE signed `JournalEntry`** committing `(frame_range, blob_id, state_hash)`! |
| **2. Large Ephemeral Scratch & Compute Buffers**                 | **> 10–100 MiB** transient working sets (video decode/transcode buffers, Parquet external sort spills, GraphBLAS temporary workspace, WASM swap).                                                                                                                       | Satisfied via `ephemeral_session_scratch` storage need (§6) on host tmpfs/disk; never enters graph or sync.                                                                                                                                                                                           |
| **3. Local Crash-Only Group-Commit WAL Staging**                 | Burst durable appends (`scale.md`: unbatched `FileJournal` `fsync` measured `5.18 ms` = `193/s` vs `2,000+/s` target). Sequential `O_APPEND` + `fdatasync` staging amortizes disk barriers across dozens of transactions.                                               | Local `WorldStorePort` / `EventLogPort` staging WAL flushes group-committed signed entries into `redb`/SQLite + NATS/Parquet asynchronously.                                                                                                                                                          |
| **4. Bulk Offline Sneakernet Archives (`IDBUNDLE` / BagIt)**     | Multi-GB offline physical transfers (USB drives, air-gapped sync).                                                                                                                                                                                                      | Pack signed graph journal entries + referenced `BlobObject` payloads into one flat `IDBUNDLE` (`id-core/src/idbundle.rs`) or BagIt RFC 8493 file; import verifies every signature and Bao hash.                                                                                                       |

---

## 6. Operator-Chosen Storage Abstraction for Apps

### 6.1 Principle: Apps Express Semantic Needs, Never Filesystem Paths

Today, apps that embed file paths (`~/.myapp/state.jsonl`, `/tmp/cache/`) break portability across browser WASM, Cloudflare Workers, Android, multi-tenant community hubs, and local-first iroh nodes (`IDEA-0021` peer/hosted equivalence). Under Track B's **Storage Needs Contract**, apps declare _what semantic guarantees they need_ in `app.toml` (`[storage.needs]`) and their Roc/Plaza capability manifest (`id-caps`), while **the operator's `id-config` storage plane (`#10194`, `#9111`) chooses the concrete backing store**!

### 6.2 Formal Storage Needs Declaration Contract (`id.storage-needs/v1`)

Extends ID's first provider family (`IDEA-0022`: `kv`, `blob` in `id-caps/src/world_caps.rs:34-60`) and plugs directly into Track D's capability expression language (`IDEA-0446`):

```toml
# Example app.toml [storage.needs] — ZERO paths, ZERO backend names!
[storage.needs.match_log]
kind = "durable_journal"
scope = "world_run"          # world_run | user | session | composite
ordering = "strict_chain"    # strict_chain | causal_dag
max_entry_bytes = 16384
retention = "forever"        # forever | days(90) | compact_after(4096)
durability = "sync_local"    # sync_local | replicated_quorum (optional preference)
required = true

[storage.needs.sprites]
kind = "blob_quota"
scope = "world"              # world | user | world_user
max_total_bytes = 52428800   # 50 MiB
max_object_bytes = 4194304   # 4 MiB
access = "shared_authorized" # private_world | shared_authorized | public_dedup
range_read = true
required = true

[storage.needs.prefs]
kind = "kv_scoped"
scope = "world_user"         # world | user | world_user
max_bytes = 65536
atomic_batch = true
required = false             # graceful degradation if absent (Track D IDEA-0446)

[storage.needs.render_buf]
kind = "ephemeral_session_scratch"
max_bytes = 16777216         # 16 MiB; survives_restart = false ALWAYS
required = false
```

### 6.3 Operator Binding Matrix (Zero App Code Changes Across All 4 Hosting Shapes)

| Declared Need               | Shape 1: Local Laptop + Friend via Iroh Ticket (`IDEA-0455`)            | Shape 2: Browser PWA / Offline WASM (`IDEA-0011`)                | Shape 3: Community Hub / VPS                           | Shape 4: Multi-TB Central Cloud Hub                                                        |
| --------------------------- | ----------------------------------------------------------------------- | ---------------------------------------------------------------- | ------------------------------------------------------ | ------------------------------------------------------------------------------------------ |
| `durable_journal`           | Local `redb` graph store + direct `/id-sync/1` to friend over iroh QUIC | IndexedDB request-batch (`port-v1.json`) + unsynced local banner | SQLite WAL + Litestream to R2 + NATS JetStream fan-out | Per-tenant D1 (`#15538`) or Postgres (`#10175`) + NATS JetStream + Parquet cold compaction |
| `blob_quota`                | Local `.iroh-store/` + Bao 16 KiB peer pull from friend                 | Browser OPFS / Cache API + HTTP/iroh-relay range fetch           | Local NVMe LRU + R2 bucket (`bucket_locator.rs`)       | Jurisdiction-partitioned R2/S3 (`#9935`) + CDN/edge range proxy                            |
| `kv_scoped`                 | Local `redb` scoped table (`id-caps` `kv.*`)                            | IndexedDB scoped object store                                    | `redb` / SQLite / Redis hot cache (`IDEA-0032`)        | Per-tenant D1 / Redis + system-of-record                                                   |
| `ephemeral_session_scratch` | OS `tmpfs` / process RAM (quota-capped, wiped on exit)                  | Browser RAM / temporary OPFS file                                | Bounded per-session `tmpfs` cgroup quota               | Ephemeral Worker memory / bounded container scratch                                        |

**Admission & Purity Interaction (Track G Cross-Reference):**

- Declaring `ephemeral_session_scratch` only $\rightarrow$ stays `Pure` (or `Reproducible-with-dependencies`) provided scratch never leaks across runs.
- Declaring `durable_journal` only (input `starting_id`, output entries) $\rightarrow$ maps cleanly to Track G's **`Journal-pure`** level!
- Declaring `blob_quota` / `kv_scoped` $\rightarrow$ **`Graph-contained`** (`Impure(StateWrite)` in `id-caps`).
- If an operator's storage profile cannot satisfy a `required = true` need (e.g., a read-only static host cannot satisfy `durable_journal`), pre-flight negotiation (`IDEA-0447`) fails closed with an exact shortfall report _before_ the app launches!

### 6.4 Strict Host-Filesystem Escape Hatch (Track D Capability Contract)

Only exceptional apps (e.g., `file-explorer`, local backup importer, IDE workspace bridge, sneakernet `IDBUNDLE` tool) may request direct host filesystem access. To prevent ambient path leaks or silent host exposure:

1. **Two Distinct Explicit Track D Capabilities (Never Implied by `[storage.needs]`):**
   - **`fs.path.scoped { scope: "per_app_folder" | "user_picked_dir", mode: "read" | "read_write", max_bytes }`:** Grants a confined directory managed by the host (using canonicalized per-component `symlink_metadata` confinement, matching ID's hardened `/api/files` rule). Classified `Impure(ExternalIo)`; visible in client pre-flight and permission diffs (`#12921`).
   - **`fs.host.explicit { path_pattern, mode, justification }`:** Demands a specific host location (e.g., `/mnt/archive` or `~/Documents/vault`). Classified as a **sensor-like / high-risk capability excluded from `*` wildcard grants** (mirroring `id-caps` Tier 3 `layout.inspect.background` exclusion discipline!), MUST display the exact requested path + justification prominently in **client pre-flight BEFORE connecting**, requires explicit per-path two-key user approval, and **degrades/refuses cleanly** on platforms without host FS (browser WASM, hosted-only remote guests)!
2. **Auditability:** Every `fs.*` invocation is metered and logged in the host capability observability envelope (`book/research/lifecycle.md:60`) without leaking raw private filenames to remote telemetry.

---

## 7. Human Namespaces Over IDs (`IDEA-0009`, `IDEA-0019`, `#9117`, `#9121`)

### 7.1 Building on ID's Existing Two-Core & Lens Foundations

ID's codebase on `main` already establishes critical building blocks that Track B connects into a complete human-facing naming system:

- **Two-Core Invariant (`id-core/src/namespace_definition.rs:15-22`):** Exactly two address cores exist — immutable `CoreKind::Content` and mutable `CoreKind::Array`. Human namespaces are **derived lenses** over those two cores, never a third core!
- **RFC-Conformant `id://` URI & Local Registries (`id-core/src/id_namespace.rs`, `#9117`, merged PR `#10979`):** Authority-scoped URIs, strict rejection of undeclared query params and userinfo, no global central registry (`S4.6`, `S4.7`).
- **Versioned Optimistic Registry State (`id-store/src/namespace_registry.rs`):** `RegistryState` authorizes first (`RegistryAuthorizer`), checks `expected_generation` (preventing silent overwrites), increments generation, and appends an `AuditEntry`.
- **Collision-Preserving Candidates & Deterministic Lenses (`id-store/src/{name_candidates.rs,name_lens.rs}`):** Every name binding is a signed `NameCandidate` (`ComparisonProfile::{Exact, NfkcCaseFold}`); collisions are **preserved as data**, never hidden; pure deterministic `Lens` functions (`LocalOverrides`, `TotalPopularity`, `InteractionCohort`, `AuthorityGroup` curation) project candidates with zero clock/network nondeterminism.
- **Anti-Mimicry Petnames (`id-core/src/petname.rs`):** Currently scopes private local petnames to user accounts (`petnames.jsonl`, never replicated) with Unicode UTS #39 `skeleton()` confusable protection (`IDEA-0146`).

### 7.2 Zooko's Triangle + Stiegler / Spritely Petname Architecture

Zooko's Triangle (Zooko Wilcox-O'Hearn, 2001, _Names: Decentralized, Secure, Human-Meaningful: Choose Two_ `[Bibliographic reference; full text not fetched on VM]`) observes that no _single_ naming layer can simultaneously be globally unique, secure (self-authenticating), and human-memorable. Marc Stiegler (_An Introduction to Petname Systems_, Feb 2005 / rev. June 2010, verified live at `skyhunter.com/marcs/petnames/IntroPetNames.html`) and the Spritely Institute (_Petnames: A humane approach to secure, decentralized naming_, Lemmer-Webber, Miller, Larson, Sills, & Yaacoby, verified live at `files.spritely.institute/papers/petnames.html`) resolve the triangle by composing **three distinct name roles** — which map 1:1 onto ID's primitives:

| Petname System Role                                 | Properties Held                                                                    | Exact Mapping in ID                                                                                                                                                                     | Visibility & UI Presentation Rule                                                                                      |
| --------------------------------------------------- | ---------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| **1. Key / Self-Authenticating ID**                 | Globally unique + Cryptographically secure (not memorable)                         | `LogicalObjectId` / `EnvelopeId` / Ed25519 `VerifyingKey` / iroh `NodeId` / `id://~<key>/...`                                                                                           | Always inspectable on hover/details; persisted as the true target inside all bookmarks and graph links!                |
| **2. Petname (Local Override)**                     | Locally memorable + Cryptographically secure (private, non-global)                 | Generalized `Petnames` (`id-core/src/petname.rs` extended from accounts → **worlds, apps, namespaces, and upstreams**), checked by UTS #39 `skeleton()`. **NEVER replicated publicly.** | Highest resolution precedence! Rendered with a distinct trusted local-petname visual badge (e.g., `★ chess`).          |
| **3. Edge Name / Proposed Name (Upstream Opinion)** | Human-memorable + Shareable across communities (explicitly scoped to an upstream!) | Graph-native `id.ns.binding/v1` + `GroupCuration` (`name_lens.rs`) signed by a named upstream authority (e.g., `"Chess-Guild's chess"` or `"Default-Upstream's chess"`).                | Rendered with explicit upstream provenance (e.g., `chess [via community-games]`) — NEVER disguised as a local petname! |

### 7.3 Graph-Native Namespace Records (`id.ns.*/v1`)

Instead of keeping namespace definitions in out-of-band JSON files or centralized DNS servers, **all shareable namespace records live natively inside the ID graph** as signed CBOR objects (`id-core/src/graph/record.rs`), inheriting ID's signature verification, partial replication, audit trails, and writer-set views:

1. **`id.ns.binding/v1` (Name → Target Binding):**
   `{ namespace_id, path_components: ["worlds", "chess"], comparison: NfkcCaseFold, target: LogicalObjectId, pinned_version?: EnvelopeId, mode: FollowCurrent | Pinned, lease_expires_at: u64, supersedes?: EnvelopeId }`.
2. **`id.ns.delegation/v1` (Hierarchical Subtree Delegation):**
   `{ parent_namespace_id, prefix: ["games"], delegate_namespace_id, delegate_authority: VerifyingKey, max_depth: u8, lease_expires_at: u64, revocable: true }`. Enables hierarchical delegation (`worlds/games/chess` → root upstream delegates `games/` to a specialized games guild without giving that guild authority over `worlds/finance/`!).
3. **`id.ns.curation/v1` (Upstream Opinion List — Bridges `name_lens.rs::GroupCuration`):**
   `{ group_id, registry_generation: u64, lens_version: 1, entries: [(path, candidate_digest, rank, reason_code)], delistings: [(candidate_digest, reason_code, evidence_ref)], lease_expires_at: u64 }`.

### 7.4 End-to-End Resolution Algorithm: `"enter the chess world"`

When a user types `"enter the chess world"` (or navigates to `id://chess` or `id://@games-guild/chess`), the client/host executes a **pure, deterministic, auditable 6-step resolution pipeline**:

```text
Input: query = "chess" (normalized via ComparisonProfile), user_profile = { petnames, upstreams[], lens_policy }

Step 0 [Self-Auth Fast Path]:
  If query is a raw self-authenticating ID or iroh ticket → return Direct(target), zero upstream lookup!

Step 1 [Local Petname Override — Stiegler/Spritely Highest Precedence]:
  Lookup query in local private Petnames table (worlds/apps/namespaces, UTS #39 skeleton-checked).
  If hit → return Resolved { target, source: LocalPetname, cached_offline: true }.

Step 2 [Explicit Upstream Qualifier Check]:
  If query names an authority/upstream (e.g. "id://@my-friend/chess" or petname-aliased upstream "@alice"):
    Resolve "@alice" via Step 1 petname → upstream VerifyingKey; restrict lookup strictly to that upstream's namespace graph.
  Else:
    Iterate user's configured default upstream list: U = [u_1, u_2, ..., u_k]
    (e.g. [local-friends-guild, community-default-curator], configurable & swappable at any time!).

Step 3 [Hierarchical Graph Walk + Delegation Verification]:
  For each upstream u_i (per composition policy: FirstMatchPriority | WeightedQuorum | DisambiguateTopK):
    Walk path segments in u_i's graph namespace from root using id.ns.delegation/v1 (checking cycle limit <= 8,
    valid Ed25519 signature, non-expired lease_expires_at, and non-revoked delegation).
    Collect all authorized id.ns.binding/v1 candidates matching path.

Step 4 [Pure Deterministic Lens Projection (name_lens.rs)]:
  Project candidate set through configured LensPolicy (LocalOverrides → AuthorityGroup → InteractionCohort / TotalPopularity).
  Deterministic tie-break: (declared_score DESC, signer_id ASC, candidate_id ASC).
  Record ALL competing candidates (collisions stay inspectable, never silently hidden!).

Step 5 [Endpoint & Freshness Resolution + Offline Cache (IDEA-0009)]:
  Check local resolution cache entry keyed by (authority, namespace_id, registry_generation, handler_schema_version):
    • Online: fetch latest generation if lease expired; verify signed proof; update cache.
    • Offline / Local-First P2P: serve last verified cached proof with explicit staleness badge
      ("resolved from @community gen 42, cached 3d ago — offline") and NEVER forge freshness!
  Resolve target LogicalObjectId → network endpoints via #10708 order (invite/ticket → pkarr → curated registry).

Step 6 [Return Verifiable ResolutionExplanation (IDEA-0230) & Rebind Guard]:
  Return { target_logical_id, pinned_or_head_envelope, provenance: { upstream, generation, lens, lease_expires_at },
           alternatives_count, rebind_warning? }.
  REBIND GUARD: If user previously entered "chess" and pinned/remembered target_A, and upstream now maps
  "chess" → target_B, surface an explicit pre-connect rebind warning ("@community changed 'chess' from A to B")
  before connecting or granting capabilities!
```

### 7.5 Name Disputes, Anti-Squatting & Jini Leasing (No Global ICANN Chokepoint)

1. **No Global Root $\implies$ No Global Squatting:** Because `id://` has no single global root (`id-core/src/id_namespace.rs:5-7`), an adversary registering `"chess"` in their own namespace affects **zero** users unless those users explicitly subscribe to the adversary's upstream!
2. **Jini-Inspired Expiring Leases (Track A Cross-Reference):** Within any shared community or default upstream, every `id.ns.binding/v1` and `id.ns.delegation/v1` carries an explicit **`lease_expires_at`** (e.g., 7–90 days, mirroring ID's existing 7-day / half-life pkarr announcement renewal in `scale.md:60` `#10706`). Abandoned or squatted names automatically lapse unless actively renewed — **while existing bookmarks pinned by `LogicalObjectId` never break**!
3. **Collision-Preserving Curation & Transparent Disputes (`IDEA-0381`):** Multiple authors can publish `NameCandidate`s for `"chess"` without racing a first-come-first-served global lock. Upstreams publish signed `GroupCuration` rankings and signed delisting/dispute records (citing evidence); if a default upstream becomes captured, spammy, or partisan, any community can fork its curation list in one graph commit and users switch their default upstream in one setting!
4. **Optional Pluggable Sybil Friction for Public Upstreams:** Community/public upstreams _may_ require `InteractionCohort` activity attestations (`name_lens.rs`), web-of-trust vouches, or optional refundable stake/escrow bonds (`IDEA-0045`) to deter mass name-spam — strictly **opt-in per upstream policy**, NEVER required for local petnames or friend-ticket P2P worlds!
5. **UTS #39 Anti-Mimicry Across Both Petnames and Upstreams:** Extend `id-core/src/petname.rs::skeleton()` confusable checks from local account petnames to world/namespace display names so `"chеss"` (Cyrillic `е`) is flagged as a confusable look-alike against `"chess"` before a user enters a phishing world!

---

## 8. Heavy-Use + Local-First P2P Verification Matrix & Measurement Plans

Every Track B component satisfies `PROMPT.md` §0's dual invariant — **zero central infrastructure for local/friend-ticket P2P** AND **horizontal/tiered scale to 100s–1,000s concurrent users and multi-TB datasets without app rewrites**:

| Track B Subsystem                   | Local-First P2P (1 Laptop + Friend via Iroh Ticket, Zero Central Infra)                                                                         | Heavy Use (100s–1,000s Concurrent Users, Multi-TB Graph + Blobs)                                                                                                        | Mandatory Measurement / Verification Plan                                                                                                                                                                                                                                                                     |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Store Pluralism**              | `redb` (`RecordStorePort`/`EventLogPort`) + local `.iroh-store/` (`BlobStorePort`) + optional flat WAL staging. Zero daemons beyond `id serve`. | Per-tenant D1 (`#15538`) / Postgres (`#10175`) hot tier + NATS JetStream (`#10215`) spine + Litestream DR + compacted Parquet/Iceberg on R2 (`$15/TB-mo`, `$0` egress). | Run `port-v1.json` + `IDEA-0021` peer/hosted equivalence oracle across `redb`, SQLite, D1, NATS, and Parquet; measure p50/p99 ingest & read at 1×/10×/100× (`#13088`), plus R2 PUT/GET cost telemetry per 1M events.                                                                                          |
| **2. Graph Tech & GraphBLAS**       | In-process `NavGraph` + `GraphIndex` (`redb` SPO/POS/OSP) + `Datafrog` + pure-Rust CSR (<100k edges). Zero C++ deps required.                   | Optional `GraphAcceleratorPort` (Apache-2.0 `libgraphblas` + BSD `LAGraph`) + Differential Dataflow live views, strictly partitioned/masked per `VisibilityScope`.      | Paired-world hidden-mutation leakage oracle (`IDEA-0161`) + RMAT benchmark at $10^5$–$10^8$ edges comparing pure-Rust CSR vs SuiteSparse:GraphBLAS wall time, RSS, and rebuild cost.                                                                                                                          |
| **3. Falcor-Style Path-Set Nav**    | Clean-room Rust `path_set.rs` lowering directly onto local `NavGraph` + local authority-scoped cache; single-process microsecond reads.         | Coalesced batched `PathSet` RPC over QUIC/HTTP/WS with `policy_epoch`-keyed cache + NATS JetStream live invalidation.                                                   | Three-surface parity fixture (CLI, API, agent) verifying identical `$atom`/`$ref`/`$error` projections, budget caps, cycle safety, and immediate post-revocation invalidation.                                                                                                                                |
| **4. Generic Blob Objects**         | `id.blob/v1` graph records + local plaintext BLAKE3 dedup + direct `iroh-blobs` Bao 16 KiB range pull over friend's iroh ticket.                | Partition-local `bucket_locator.rs` keyed AEAD dedup on R2/S3 (`#9935`) + hot NVMe LRU + swarm chunk fetch (`#2261`) + 2-phase fenced `GenerationAuthority` GC.         | Chaos GC test (concurrent upload/resurrection/delayed `DeleteObject`), COAF cross-tenant dedup isolation proof, Bao corrupt-chunk rejection, and caller-level streaming ceiling / oversize abort-policy verification extending the already-shipped `media.rs:456-484, 741-863` pre-growth ceiling unit suite. |
| **5. Graph-Native Journals**        | Single-writer `id.journal/v1` chain in local `redb`; synced directly to friend via `/id-sync/1`; local flat-file ring + batch bridge if >1k Hz. | Fast-resume via `(starting_id, latest_id)` + `JournalCheckpoint` chains ($O(K)$ vs $O(N)$), `O(                                                                         | WriterSet                                                                                                                                                                                                                                                                                                     | )` indexed successor lookup immune to predecessor spam, Parquet cold tiering for old epochs. | Adversarial predecessor-forgery fixture (100k unauthorized `prev=X` spam + authorized equivocation fork proof + cross-journal checkpoint splice), plus benchmark of cold $O(N)$ vs checkpoint $O(K)$ restore at $10^6$ entries. |
| **6. Operator Storage Abstraction** | `app.toml` `[storage.needs]` auto-bound to local `redb`/`.iroh-store/`/`tmpfs`; `fs.host.explicit` prompts user locally before granting.        | Identical `app.toml` bound by operator `id-config` to D1/Postgres/NATS/R2; `fs.host.explicit` refused cleanly on hosted-only/browser shapes in pre-flight.              | Portability fixture: run one unchanged Roc app (`chess` + `notes` + `media`) across local `redb`, browser IndexedDB, and hosted D1+R2 verifying identical state hashes (`IDEA-0021`).                                                                                                                         |
| **7. Human Namespaces**             | Local private petnames (`petname.rs`) + cached upstream proofs work 100% offline; direct iroh tickets bypass upstreams completely.              | Graph-native `id.ns.{binding,delegation,curation}/v1` + multi-upstream composition + Jini leases + deterministic `name_lens.rs` + UTS #39 confusable guards.            | Offline cached-resolution oracle, upstream rebind-warning test, UTS #39 homoglyph mimicry test, lease-expiry reclamation test, and concurrent generation-conflict test (`namespace_registry.rs`).                                                                                                             |

---

## Ideas for the inventory

### Updates to Existing Phase 0 Entries (`IDEA-0001..0457`)

Phase 2 aggregation should **update these 18 existing Phase 0 entries in place** (preserving stable IDs, never creating duplicates):

| Existing ID | Phase 0 Status                                                         | Recommended Phase 2 Update from Track B                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ----------- | ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0007` | `open-issue` (`[10192, 16025]`)                                        | Remove stale closed `#16025` from `issues` (keep `[10192]`); link `#17198` follow-on and Track B §1/§5 admission rules.                                                                                                                                                                                                                                                                                                                                                                                                      |
| `IDEA-0009` | `recorded`                                                             | Extend statement & sources with Track B §7 graph-native `id.ns.{binding,delegation,curation}/v1` records, offline cached proof staleness badges, and upstream rebind-warning guard; add `depends_on` link to `IDEA-0019`, `IDEA-TB-07`, `IDEA-TB-08`.                                                                                                                                                                                                                                                                        |
| `IDEA-0011` | `recorded`                                                             | Link Track B §1.2/§6 browser hosting shape binding (`durable_journal`/`kv_scoped` -> IndexedDB with explicit local-only unsynced UI disclosure).                                                                                                                                                                                                                                                                                                                                                                             |
| `IDEA-0012` | `open-issue` (`[10194]`)                                               | Link Track B §6 operator binding matrix proving `StorageProfile` + `DataTier` planes satisfy app `[storage.needs]` without coupling to `PeerClass`/`NamespaceRegistry`.                                                                                                                                                                                                                                                                                                                                                      |
| `IDEA-0014` | `recorded`                                                             | Add Track B §1 source; confirm `MessageStreamPort` (NATS primary, Kafka-wire optional) and `ObjectBucketPort` (Parquet/Iceberg + Litestream/HTTP-VFS SQLite) preserve strict one-port-per-adapter non-flattening.                                                                                                                                                                                                                                                                                                            |
| `IDEA-0015` | `open-issue` (`[7612]`)                                                | Update with Track B §3 clean-room Rust `path_set.rs` contract over `id-core/src/graph/navigation.rs` (provenance-carrying `$atom`/`$ref`/`$error`, `policy_epoch`-keyed cache, zero ambient network derefs, live invalidation).                                                                                                                                                                                                                                                                                              |
| `IDEA-0019` | `recorded`                                                             | Record that design `#9117` is **CLOSED** (PR `#10979`, merged `2026-11-17`, implemented in `id-core/src/id_namespace.rs`); shift remaining work to human-phrase / default-upstream resolution (`IDEA-0009`, `IDEA-TB-07`).                                                                                                                                                                                                                                                                                                   |
| `IDEA-0030` | `recorded`                                                             | Reconcile with `#15538` (`IDEA-0433` ruling): frame the SQL `EventStoreBackend` port over `id-store/src/turso.rs` row tables as the shared SQL-row engine usable by self-hosted SQLite/libSQL/Turso AND Cloudflare D1 (swapping transport driver only).                                                                                                                                                                                                                                                                      |
| `IDEA-0032` | `recorded`                                                             | Cross-link Track B §1.3 matrix and §6 `kv_scoped` operator binding (Redis hot tier as optional Stage A hub cache behind `RecordStorePort`, never required locally).                                                                                                                                                                                                                                                                                                                                                          |
| `IDEA-0068` | `recorded` -> `shipped` (code) / DOC-01 drift                          | **Already landed on `main`:** `MediaStream::push_frame` (`pkgs/id/crates/id-store/src/media.rs:456-484`, commits `832ec8f9` & `0628e689`, unit tests `media.rs:741-863`) enforces `checked_add` aggregate `self.ceiling <= MAX_MEDIA_BYTES` before buffer growth. Mark implementation complete; only stale `pkgs/id/book/research/research-media.md:11` (pinned to `7310a957`, DOC-01 book drift — matching Track I's audit) and deciding/documenting `Oversize` non-terminal vs auto-abort semantics (`IDEA-TB-11`) remain. |
| `IDEA-0154` | `open-issue` (`[10215]`)                                               | Elevate priority within Tier 2/3: Track B §1.2 identifies **Apache-2.0 NATS + JetStream (with Leaf Nodes)** as ID's primary `MessageStreamPort` replication spine over archived/BSL-1.1 Redpanda!                                                                                                                                                                                                                                                                                                                            |
| `IDEA-0229` | `open-issue` (`[10236]`)                                               | Attach Track B §2.1 live 2026-12-02 graph-tech survey (KuzuDB archived, SurrealDB BSL-1.1, FalkorDB SSPL/AGPL, Oxigraph Apache-2.0, Datafrog Apache-2.0, SQL/PGQ view over ID triples).                                                                                                                                                                                                                                                                                                                                      |
| `IDEA-0442` | `inferred` -> `recorded`                                               | Promote from `inferred` to `recorded` (`kind = "proposal"`); add **CC-BY-NC-4.0 warning** against `graphblas_sparse_linear_algebra` crate, specify Apache-2.0 thin `bindgen` over `DrTimothyAldenDavis/GraphBLAS` + BSD `LAGraph`, and add `depends_on = "IDEA-0014, IDEA-0161, IDEA-TB-03"`.                                                                                                                                                                                                                                |
| `IDEA-0443` | `inferred` -> `recorded`                                               | Promote from `inferred` to `recorded` (`kind = "proposal"`); **narrow scope** to optional Kafka-wire external enterprise connector (`id-stream-kafka`) due to verified `redpanda-data/redpanda` GitHub archive (`2026-11-12`) + BSL 1.1 multi-tenant topic restriction; defer behind NATS JetStream (`IDEA-0154`).                                                                                                                                                                                                           |
| `IDEA-0444` | `inferred` -> `recorded`                                               | Promote from `inferred` to `recorded` (`kind = "proposal"`); split cleanly into two concrete adapters (`IDEA-TB-09` Compacted Parquet+Iceberg cold store and `IDEA-TB-10` Litestream/HTTP-VFS SQLite-in-S3) justified by verified 50× D1-vs-R2 cost delta (\$750/TB vs \$15/TB).                                                                                                                                                                                                                                             |
| `IDEA-0445` | `inferred` -> `recorded` (evaluation complete -> disposition recorded) | Record **empirical evaluation verdict (`2026-12-02`)**: zero Rust Netflix-Falcor crates exist on crates.io/GitHub (disambiguated from `FalkorDB`/`falkordb-rs`); close evaluation by clean-room implementing path-sets inside `IDEA-0015` (`#7612`).                                                                                                                                                                                                                                                                         |
| `IDEA-0449` | `inferred` -> `recorded`                                               | Promote to `recorded` (`kind = "half-design"`, `tier = 2` candidate); attach Track B §5 `id.journal/v1` contract (`starting_id`, optional `latest_id`, 4-layer predecessor-forgery defense, `O(                                                                                                                                                                                                                                                                                                                              | WriterSet | )`anti-spam index, honest flat-file exceptions);`unblocks = "IDEA-0451, IDEA-0456"`. |
| `IDEA-0450` | `inferred` -> `recorded`                                               | Promote to `recorded` (`kind = "half-design"`, `tier = 2` candidate); attach Track B §4 `id.blob/v1` generic BlobObject schema, typed lineage (`id/succeeds`, `id/derives-from`, `id/thumbnail-of`, `id/caption-for`), 16 KiB Bao streaming, 3-tier dedup policy, and unified `GenerationAuthority` GC (noting `media.rs:456-484` pre-growth aggregate ceiling is already enforced via `832ec8f9` & `0628e689`; track stale `research-media.md:11` DOC-01 refresh & `Oversize` abort semantics under `IDEA-TB-11`).          |

### New Candidate Inventory Entries (TOML)

All entries below use provisional IDs `IDEA-TB-01`..`IDEA-TB-11`, follow the **exact Phase 0 `idea-inventory.toml` schema**, and represent net-new architectural items surfaced by Track B that do not duplicate `IDEA-0001..0457`:

```toml
[[idea]]
id = "IDEA-TB-01"
title = "Operator-chosen storage needs declaration contract for apps"
statement = "Apps declare semantic storage needs (durable_journal, blob_quota, kv_scoped, ephemeral_session_scratch) in app.toml and capability manifests rather than filesystem paths; operators bind those needs via id-config planes to local redb/iroh, IndexedDB, SQLite+Litestream, D1, Postgres, NATS, or R2/Parquet without app code changes."
area = "store-and-data"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
depends_on = "IDEA-0012 (#10194), IDEA-0014, IDEA-0022, IDEA-0446, IDEA-0449, IDEA-0450"
unblocks = "IDEA-0021, IDEA-0455, Track D client pre-flight, Track G purity enforcement"

[[idea]]
id = "IDEA-TB-02"
title = "Explicit host-filesystem escape-hatch capabilities (fs.path.scoped and fs.host.explicit)"
statement = "Worlds genuinely requiring host filesystem locations must declare either fs.path.scoped (confined per-app or user-picked directory) or fs.host.explicit (sensor-like high-risk capability excluded from wildcard grants), surfaced prominently in Track D client pre-flight before connecting and cleanly refused on browser/hosted-only platforms."
area = "capabilities"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
depends_on = "IDEA-0001, IDEA-0446, IDEA-0447, IDEA-TB-01"
unblocks = "Phase 3 App Development specialization tutorial, safe file-explorer/backup apps"

[[idea]]
id = "IDEA-TB-03"
title = "Capability-masked GraphAcceleratorPort boundary for SuiteSparse:GraphBLAS and Differential Dataflow"
statement = "Define a rebuildable out-of-band GraphAcceleratorPort enforcing strict per-VisibilityScope matrix partitioning or pre-algorithm edge masking (and policy_epoch invalidation) so GraphBLAS/LAGraph analytics and Differential Dataflow live views can never leak unauthorized edges via PageRank, shortest-path, or community outputs; use thin Apache-2.0 bindgen FFI (never CC-BY-NC-4.0 wrappers)."
area = "graph-and-query"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
depends_on = "IDEA-0014, IDEA-0161 (#13583), IDEA-0227, IDEA-0442"
unblocks = "IDEA-0384 large-scale recommendations, hub-scale graph analytics at 10^6-10^9 edges"

[[idea]]
id = "IDEA-TB-04"
title = "Graph-native journal checkpoint attestation chain, O(log N) skip-links, and anti-spam successor index"
statement = "Extend graph-native app journals (id.journal/v1) with chained signed JournalCheckpoint records (binding starting_id, chain_acc_hash, and optional state snapshot blob) for safe O(K) latest_id resume, power-of-2 skip_prev links for O(log N) time-travel bisection, and a (journal_id, signer_key, prev_id, seq) index making journal reads O(|WriterSet|) and immune to unauthorized accept-all predecessor spam."
area = "store-and-data"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
depends_on = "IDEA-0005, IDEA-0008, IDEA-0449, IDEA-0450"
unblocks = "IDEA-0456 time-travel debugging, Track G journal-pure fast replay at 10^6 entries"

[[idea]]
id = "IDEA-TB-05"
title = "Flat-file high-frequency capture to graph-journal batch-ingest bridge"
statement = "Provide a standard host bridge for workloads exceeding 1,000-10,000 events/sec or sub-millisecond tick budgets (120 Hz simulations, raw telemetry): append to a local flat-file ring or MAC-authenticated stream and periodically seal segments into compressed BlobObjects committed by single signed graph-journal segment entries."
area = "store-and-data"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
depends_on = "IDEA-0242, IDEA-0449, IDEA-0450"
unblocks = "IDEA-0448 high-FPS Kitty/Bevy worlds, IDEA-0457 large simulations"

[[idea]]
id = "IDEA-TB-06"
title = "Three-tier blob deduplication policy and unified fenced physical GC activation"
statement = "Enforce distinct blob deduplication scopes — full local single-user BLAKE3 dedup, strictly per-(tenant, jurisdiction) keyed-locator AEAD dedup in shared buckets (preventing cross-tenant COAF oracles and convergent-encryption brute-force leaks), and opt-in public-scope dedup — coupled with activating physical deletion over id-store's ReferenceIndex + GenerationAuthority once waiting-pool and upload-intent leases are wired."
area = "store-and-data"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
issues = [9935]
depends_on = "IDEA-0020, IDEA-0169, IDEA-0450"
unblocks = "Safe TB-scale multi-tenant blob storage, federated delete space reclamation (#2091)"

[[idea]]
id = "IDEA-TB-07"
title = "Generalized Stiegler/Spritely petname overrides and multi-upstream namespace resolution"
statement = "Generalize id-core/src/petname.rs (with UTS #39 confusable skeleton checks) from accounts to worlds, apps, namespaces, and upstreams, and implement the 6-step graph-native resolution pipeline ('enter the chess world') composing local petnames, user-configured default upstream lists, hierarchical id.ns.delegation/v1 walks, deterministic name_lens.rs projections, offline cached proofs, and pre-connect upstream rebind warnings."
area = "identity"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
depends_on = "IDEA-0009, IDEA-0019, IDEA-0146, IDEA-0230"
unblocks = "Human-readable world entry without global ICANN root, phishing-resistant bookmarking"

[[idea]]
id = "IDEA-TB-08"
title = "Jini-inspired expiring leases and pluggable anti-squatting policies for graph namespace bindings"
statement = "Add mandatory lease_expires_at fields and active renewal semantics to graph-native id.ns.binding/v1 and id.ns.delegation/v1 records so abandoned names reclaim cleanly without breaking pinned LogicalObjectId bookmarks, paired with opt-in per-upstream Sybil friction (InteractionCohort attestations, web-of-trust vouches, or refundable escrow bonds)."
area = "discovery"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
depends_on = "IDEA-0009, IDEA-0040, IDEA-0381, IDEA-TB-07"
unblocks = "Squatter-resistant community and public upstream registries without global gatekeepers"

[[idea]]
id = "IDEA-TB-09"
title = "Tiered Parquet + Apache Iceberg cold-history compactor on ObjectBucketPort"
statement = "Implement a background compactor sealing cold signed graph events and triples from hot redb/SQLite/JetStream stores into 64-256 MiB Zstd-compressed Parquet files (sorted by tenant/graph/predicate/subject/seq with Bloom filters) committed via Apache Iceberg (iceberg-rust) or signed ID snapshot manifests on S3/R2, avoiding small-file PUT cost blowups while enabling Range-read cold analytics at $10-$15/TB-month."
area = "store-and-data"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
depends_on = "IDEA-0014, IDEA-0181, IDEA-0444"
unblocks = "TB-scale affordable cold history (50x cheaper than D1 rows), GraphBLAS batch ingest"

[[idea]]
id = "IDEA-TB-10"
title = "SQLite-in-S3/R2 single-writer Litestream backup and read-only HTTP-VFS archive adapters"
statement = "Package two strictly separated SQLite-in-bucket profiles behind ObjectBucketPort: (1) single-writer epoch-fenced Litestream LTX WAL streaming for cheap VPS/community-hub disaster recovery and #13744 restore drills, and (2) immutable content-addressed SQLite snapshots queried read-only over HTTP Range VFS (Apache-2.0/MIT, avoiding AGPL) for zero-server static world archives."
area = "store-and-data"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
depends_on = "IDEA-0014, IDEA-0036 (#7572), IDEA-0170 (#13744), IDEA-0444"
unblocks = "Low-cost single-writer hub DR, zero-server browser/CLI queryable world archives"

[[idea]]
id = "IDEA-TB-11"
title = "Refresh stale research-media.md ceiling finding and decide MediaStream oversize abort semantics"
statement = "Update pkgs/id/book/research/research-media.md:11 (currently pinned to commit 7310a957) to reflect that MediaStream::push_frame in pkgs/id/crates/id-store/src/media.rs:456-484 already enforces checked pre-growth aggregate ceilings (self.ceiling <= MAX_MEDIA_BYTES, landed in commits 832ec8f9 and 0628e689, resolving IDEA-0068), and explicitly decide and document whether Err(MediaError::Oversize) at media.rs:466-477 should retain its current non-terminal behavior (leaving self.end == None and previously buffered bytes intact until caller finish_discarded or finish_artifact) or immediately auto-abort and release self.buffered."
area = "store-and-data"
kind = "todo"
size = "S"
tier = 3
status = "recorded"
sources = ["pkgs/id/book/research/research-media.md", "pkgs/id/crates/id-store/src/media.rs:456-484", "doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md"]
depends_on = "IDEA-0068"
unblocks = "DOC-01 research-media.md parity and explicit MediaStream oversize abort contract for IDEA-0450"
```

---

## Candidate issues

### Existing Open Issues to Comment / Link (No Twin Issue)

Every issue below was verified **`OPEN`** live on `developing-today/code` on `2026-12-02`. In Phase 2, post a concise research-link comment on each rather than filing duplicates:

| Open Issue                                                                                                                          | Live Title                                                                                                     | Link / Research Delta from Track B                                                                                                                                                                                             |
| ----------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `#10192`                                                                                                                            | Implement ordered lifecycle hooks and fixed acceptance gate                                                    | Link Track B §1.1 & §5.3 (`id.journal/v1` entry admission + `IDEA-0007` cleanup of stale closed `#16025`).                                                                                                                     |
| `#10194`                                                                                                                            | Model peer, link, storage, tier, and namespace planes independently                                            | Link Track B §1.1 & §6.3 operator storage-needs binding matrix across all 4 hosting shapes.                                                                                                                                    |
| `#10215`                                                                                                                            | Prototype additive NATS stream adapter                                                                         | Link Track B §1.2.C: elevate NATS + JetStream (Apache-2.0, Leaf Nodes) as primary `MessageStreamPort` spine over archived/BSL-1.1 Redpanda (`IDEA-0443`), pinning `exactly_once = false` contract.                             |
| `#7612`                                                                                                                             | id: implement native graph navigation API v1 (per #5831 decision record)                                       | Link Track B §3 (`IDEA-0445` empirical verdict: zero Rust Netflix-Falcor crates exist; clean-room `path_set.rs` lowering directly over `id-core/src/graph/navigation.rs` with `policy_epoch`-keyed cache & live invalidation). |
| `#10236`                                                                                                                            | Evaluate query-language options without selecting one by default                                               | Link Track B §2.1 live 2026-12-02 graph-tech survey (archived KuzuDB, BSL SurrealDB, SSPL/AGPL FalkorDB, Apache-2.0 Oxigraph/Datafrog, SQL/PGQ capability view over ID triples).                                               |
| `#9935`                                                                                                                             | id: partition-local world blobs — per-jurisdiction R2 binding, world-reference indexing, local dedup + safe GC | Link Track B §4.4–§4.5 (`IDEA-TB-06`: 3-tier dedup avoiding cross-tenant COAF & convergent-encryption leaks + unified `ReferenceIndex`/`GenerationAuthority` physical GC activation).                                          |
| `#15538`                                                                                                                            | impl(id): rehome hosted tenant event log and blob references onto per-tenant D1                                | Link Track B §1.2.D live cost proof (D1 \$750/TB-mo vs R2 \$15/TB-mo = 50× delta) reinforcing per-tenant D1 for hot small metadata only + R2 for blobs/Parquet cold archives.                                                  |
| `#10175`                                                                                                                            | Add Postgres capability profile without core changes                                                           | Link Track B §1.3 matrix confirming contingent V4 hub role behind `RecordStorePort`/`EventLogPort`.                                                                                                                            |
| `#10214`                                                                                                                            | Add durable outbox recovery and at-least-once hook delivery                                                    | Link Track B §1.2.C: NATS JetStream at-least-once consumer contract depends directly on `#10214` stable-ID outbox recovery.                                                                                                    |
| `#13583`                                                                                                                            | id/atlas: define and verify visibility of derived graph and search results per reader profile                  | Link Track B §2.3 capability-masked `GraphAcceleratorPort` invariant (zero hidden-edge leakage in GraphBLAS PageRank/CC/SSSP).                                                                                                 |
| `#2091`                                                                                                                             | id: delete requests, server delete policies, federated delete replication                                      | Link Track B §4.5: federated delete drops references/tombstones; local fenced `GenerationAuthority` GC reclaims bytes safely after grace period.                                                                               |
| `#2261` / `#2262`                                                                                                                   | Swarm chunk-range retrieval & partial-holder re-serving over `iroh-blobs`                                      | Link Track B §4.3 & §4.6: `id.blob/v1` `bao_chunk_log = 4` (16 KiB) range-pull integration.                                                                                                                                    |
| `#7572` / `#7573`                                                                                                                   | Spill v2 phase 1 (lease failover) & phase 2 (read replicas)                                                    | Link Track B §1.2.B/D: single-writer epoch lease discipline required for Litestream S3 SQLite backups and Turso/libSQL read replicas.                                                                                          |
| `#13744`                                                                                                                            | hosted worlds v2 Q2 — restore drills + drill record                                                            | Link Track B §1.2.D (`IDEA-TB-10` Litestream LTX WAL recovery drills).                                                                                                                                                         |
| `#6277` _(note: `#10712` and all five child slices `#18465`–`#18469` closed `COMPLETED` `2026-12-02`, leaving parent `#6277` open)_ | Discovery, registry & federation core topic                                                                    | Link Track B §7.3–§7.5: graph-native `id.ns.curation/v1`, freshness/staleness display badges (`#18465`), curation signals (`#18466`), Jini-style lease renewal, and anti-squatting curation feeds.                             |
| `#18039`                                                                                                                            | deps(pkgs/id): iroh stack bump blocked until `iroh-docs` moves                                                 | Link Track B §4.3 confirmation that `id.blob/v1` (`raw-blake3-256` + `bao_chunk_log = 4`) stays wire-invariant across `iroh-blobs` upgrades.                                                                                   |

### New GitHub Issues to File

Each candidate issue below is verified to have **no existing open twin** in the live 117-issue `app/id` corpus (`2026-12-02`):

1. **`feat(id-store): define generic graph BlobObject (id.blob/v1) with typed lineage links and unified Bao/GC wiring`**
   - **Labels:** `app/id`, `kind/feature`, `effort/m`
   - **Inventory IDs:** `IDEA-0450`, `IDEA-TB-06` (`Refs #18437`)
   - **Dependencies:** `IDEA-0014`, `#9935` (for hosted partition binding)
   - **Acceptance Criteria:**
     - Canonical CBOR `id.blob/v1` graph record schema carrying `logical_id`, `content_id` (`raw-blake3-256`), `bao_chunk_log = 4`, `byte_len`, `media_type`, `encryption`, `residency_scope`, optional `BlobMetadata` (zero payload bytes in graph store).
     - Typed lineage predicates (`id/succeeds`, `id/derives-from`, `id/thumbnail-of`, `id/caption-for`) validated by `id-core/src/graph/version.rs` rules; `id/thumbnail-of` enforces inherited source read restriction.
     - Unified reachability root collector over live graph records + waiting pool + `RetentionPin` + upload `ReferenceIntent` leases wired to `ReferenceIndex` + `GenerationAuthority`; chaos test proves concurrent upload/resurrection cannot be clobbered by delayed `DeleteObject(key_g)`.
     - Cross-tenant dedup isolation fixture proves zero COAF leak across tenant partitions.

2. **`docs(id): refresh stale research-media.md:11 ceiling finding and clarify MediaStream oversize abort semantics`**
   - **Labels:** `app/id`, `kind/docs`, `kind/enhancement`, `effort/s`
   - **Inventory IDs:** `IDEA-TB-11`, `IDEA-0068` (`Refs #18437`)
   - **Evidence:** `pkgs/id/book/research/research-media.md:11` (stale snapshot pinned to commit `7310a957`) vs `pkgs/id/crates/id-store/src/media.rs:406, 417-422, 456-484, 741-863` (checked pre-growth `self.ceiling <= MAX_MEDIA_BYTES` enforcement already landed in commits `832ec8f9` & `0628e689`).
   - **Acceptance Criteria:**
     - Update `pkgs/id/book/research/research-media.md:11` (DOC-01 drift) to document that `MediaStream::push_frame` already enforces checked pre-growth aggregate ceilings (`832ec8f9`, `0628e689`) and mark `IDEA-0068` code complete in `idea-inventory.toml`.
     - Explicitly decide and document (in `media.rs` rustdoc and `research-media.md`) whether `Err(StreamError::Media(MediaError::Oversize { .. }))` at `media.rs:466-477` should retain its current non-terminal behavior (leaving `self.end == None` and previously buffered bytes intact until the caller calls `finish_discarded("outside_ceiling")` or `finish_artifact()`, asserted at `media.rs:762-766, 838-844`) or switch/add an auto-aborting terminal behavior that immediately releases `self.buffered` on oversize; add caller-level tests matching the chosen contract.

3. **`feat(id-store): implement graph-native app journal contract (id.journal/v1) with forgery-resistant writer sets and checkpoint fast-resume`**
   - **Labels:** `app/id`, `kind/feature`, `priority/high`, `effort/l`
   - **Inventory IDs:** `IDEA-0449`, `IDEA-TB-04` (`Refs #18437`)
   - **Dependencies:** `#10192`, `IDEA-0005`, `IDEA-0008`, `IDEA-0450`
   - **Acceptance Criteria:**
     - Canonical CBOR `id.journal.{genesis,entry,checkpoint}/v1` records supporting `WorldRun`, `User`, `Session`, and `Composite` scopes in both `StrictChain` and `CausalDag` modes.
     - Reader API `open_journal(starting_id, latest_id, writer_policy, checkpoint_policy)` achieves $O(K)$ resume from verified `JournalCheckpoint` + power-of-2 `skip_prev` bisection, while supporting full $O(N)$ audit back to `starting_id`.
     - Dedicated `(journal_id, signer_key, prev_id, seq)` index + adversarial test suite proving: (a) 100,000 unauthorized accept-all `prev=X` spam records are ignored in `O(|WriterSet|)` time; (b) authorized `StrictChain` equivocation freezes at fork point with cryptographic `ForkProof`; (c) cross-journal checkpoint splicing and hub rollback are rejected.

4. **`feat(id-worlds): add flat-file high-frequency capture to graph-journal batch-ingest bridge`**
   - **Labels:** `app/id`, `kind/enhancement`, `effort/m`
   - **Inventory IDs:** `IDEA-TB-05` (`Refs #18437`)
   - **Dependencies:** `IDEA-0449`, `IDEA-0450`, `IDEA-0242`
   - **Acceptance Criteria:**
     - Local flat-file/MAC ring captures >10,000 frames/sec at <1 ms p99 tick overhead without per-frame Ed25519 signing, periodically sealing compressed segments as `BlobObject`s committed via single signed `id.journal.entry/v1` segment records.
     - Benchmark in `pkgs/id/benches/` verifies throughput, crash recovery, and exact replay equivalence against the sealed journal.

5. **`feat(id-caps): define operator-chosen [storage.needs] declaration contract and explicit Track D fs.path.scoped / fs.host.explicit capabilities`**
   - **Labels:** `app/id`, `kind/feature`, `priority/high`, `effort/l`
   - **Inventory IDs:** `IDEA-TB-01`, `IDEA-TB-02` (`Refs #18437`)
   - **Dependencies:** `#10194` (`IDEA-0012`), `IDEA-0014`, `IDEA-0022`, `IDEA-0446`, `IDEA-0447`
   - **Acceptance Criteria:**
     - `app.toml` `[storage.needs]` schema (`durable_journal`, `blob_quota`, `kv_scoped`, `ephemeral_session_scratch`) + operator `id-config` binding resolvers for local `redb`/`.iroh-store/`, browser IndexedDB, and hosted D1/R2/NATS.
     - Explicit Track D capabilities `fs.path.scoped` and `fs.host.explicit` (excluded from `*` wildcard grants), surfaced in pre-flight negotiation with exact shortfall reporting on unsupported hosts.
     - Portability fixture proves an unchanged Roc app runs identically across local P2P and hosted operator bindings (`IDEA-0021`).

6. **`feat(id-core): implement clean-room Falcor-style typed Path-Set query planner and authority-scoped normalized cache over NavGraph`**
   - **Labels:** `app/id`, `kind/feature`, `effort/l`
   - **Inventory IDs:** `IDEA-0015` (extends `#7612`), `IDEA-0445` (`Refs #18437`)
   - **Dependencies:** `#7612`, `id-core/src/graph/navigation.rs`
   - **Acceptance Criteria:**
     - Pure-Rust `path_set.rs` parsing bounded `Field`/`KeySet`/`Edge`/`Range`/`Cursor` path sets and lowering to `NavGraph` / `GraphIndex` plans under hard `(max_derefs, max_nodes, max_bytes, max_steps)` ceilings.
     - Emits provenance-carrying `id/atom`, `id/ref` (zero ambient remote deref), and non-revealing `id/error` envelopes.
     - Normalized cache keyed by `(principal_id, policy_epoch, content_frontier, canonical_path)` with request coalescing and immediate eviction on `policy_epoch` bump or live invalidation; negative-control test proves zero cross-principal cache leakage.

7. **`feat(id-graph-blas): prototype optional capability-masked GraphAcceleratorPort over Apache-2.0 SuiteSparse:GraphBLAS + LAGraph`**
   - **Labels:** `app/id`, `kind/research`, `kind/performance`, `effort/l`
   - **Inventory IDs:** `IDEA-0442`, `IDEA-TB-03` (`Refs #18437`)
   - **Dependencies:** `IDEA-0014`, `#13583` (`IDEA-0161`)
   - **Acceptance Criteria:**
     - Cargo-feature-gated thin Apache-2.0 `bindgen` FFI crate over system `libgraphblas` (`v10.x`, Apache-2.0) and `liblagraph` (BSD-3-Clause) — explicitly zero CC-BY-NC-4.0 crates; runtime C JIT disabled in sandboxed mode.
     - Enforces per-`VisibilityScope` partitioned matrices or pre-algorithm edge masking; paired-world leakage test verifies hidden-edge mutations cause 0.0 bit-level drift in visible PageRank/BFS/CC outputs.
     - RMAT benchmark ($10^5$–$10^8$ edges) publishes measured speedup/RSS crossover vs pure-Rust CSR before any production default changes.

8. **`feat(id-store): implement tiered Parquet + Iceberg cold-history compactor and S3/R2 SQLite Litestream/HTTP-VFS adapters`**
   - **Labels:** `app/id`, `kind/feature`, `effort/l`
   - **Inventory IDs:** `IDEA-0444`, `IDEA-TB-09`, `IDEA-TB-10` (`Refs #18437`)
   - **Dependencies:** `IDEA-0014`, `IDEA-0181`, `#7572`, `#13744`
   - **Acceptance Criteria:**
     - Background compactor writes 64–256 MiB Zstd Parquet files (`parquet v60.x`, `iceberg v0.11.x`) with min/max stats & Bloom filters over `ObjectBucketPort`; integration test proves Range-read cold query correctness and measures PUT amplification reduction (>1,000× vs per-event files).
     - Epoch-fenced Litestream LTX restore drill adapter (single-writer lock enforced) + immutable read-only SQLite HTTP-VFS archive exporter/reader (Apache-2.0/MIT only; zero AGPL deps).

9. **`feat(id-store): generalize Stiegler/Spritely petnames and graph-native leased human namespace resolution ('enter the chess world')`**
   - **Labels:** `app/id`, `kind/feature`, `priority/high`, `effort/l`
   - **Inventory IDs:** `IDEA-0009`, `IDEA-TB-07`, `IDEA-TB-08` (`Refs #18437`)
   - **Dependencies:** `id-core/src/{petname.rs,id_namespace.rs}`, `id-store/src/{namespace_registry.rs,name_candidates.rs,name_lens.rs}`, `IDEA-0230`
   - **Acceptance Criteria:**
     - Graph-native `id.ns.{binding,delegation,curation}/v1` signed CBOR records with mandatory `lease_expires_at` renewal semantics and opt-in upstream Sybil policies (`InteractionCohort`, vouches, or escrow hook).
     - Generalized local `Petnames` (accounts, worlds, apps, namespaces, upstreams) with UTS #39 confusable skeleton checks across both petnames and upstream labels.
     - 6-step deterministic resolver with multi-upstream composition, offline cached proof serving with explicit staleness badges, verifiable `ResolutionExplanation`, and pre-connect upstream rebind warning when a known name changes target `LogicalObjectId`.

10. **`feat(id-stream-kafka): optional contingent Kafka-wire MessageStreamPort connector (Redpanda / Kafka / WarpStream enterprise interop)`**
    - **Labels:** `app/id`, `kind/enhancement`, `priority/low`, `effort/m`
    - **Inventory IDs:** `IDEA-0443` (`Refs #18437`)
    - **Dependencies:** `IDEA-0014`, `#10215` (NATS JetStream proves `MessageStreamPort` first)
    - **Acceptance Criteria:**
      - Contingent V4 adapter (`rdkafka v0.40+`) speaking standard Kafka protocol over static operator-managed partitioned topics (explicitly avoiding dynamic per-tenant topic creation that triggers Redpanda BSL 1.1 restrictions) and passing the shared `MessageStreamPort` conformance suite.

## 2026-12-09T23-40-00Z Implementation: deduplication scopes first slice (#21506)

The first slice of `IDEA-0560` adds `id_store::dedup_scope`. The
physical deduplication key now depends on the scope content is stored
in: `Local` (a single-user store, keyed by content), `Tenant` (one
tenant in one jurisdiction of a shared bucket, a BLAKE3 keyed hash under
a host-held secret for that pair) and opt-in `Public` (its own content
namespace). `DedupIndex` answers "stored or deduplicated" only inside the
scope asked about, so a shared bucket's answer never changes with what
other tenants, jurisdictions or scopes hold, which closes the
confirmation-of-a-file oracle. A shared bucket refuses `Local`, and a
tenant pair with no secret is refused rather than downgraded. The keyed
locator AEAD wiring into the bucket adapter and physical deletion over
the reference index and generation authority remain open under #21506.

## 2026-12-09T23-55-00Z Implementation: high-frequency capture bridge first slice (#21503)

`IDEA-0559` lands as `id_worlds::capture_bridge`. A `CaptureRing` appends
each frame to a local flat file as `[seq][len][frame][mac]`, chaining a
keyed BLAKE3 MAC under a host-held key, so the per-frame cost is one append
and one keyed hash with no signature. Every 256 frames or 2,000 ms (caller
supplied time), `seal` compresses the pending frames with zlib into one
`id.blob/v1` object (`application/vnd.id.capture-segment`) and commits it
with one signed `id.journal.entry/v1` whose inline payload
(`id.capture.segment/v1`) carries the frame range, the blob's envelope id
and the public state hash before and after the segment. `ReplayCursor`
checks the bytes against the signed blob, the entry against the blob,
sequence continuity and the recomputed state chain, and returns the exact
frames. Recovery keeps every verified record, truncates a torn tail, and
fails closed on an altered record or the wrong key. Still open under
#21503: the throughput and p99 tick benchmark in `pkgs/id/benches/`, and
wiring the bridge into a live world host.
