# Track C Research — The Graph Layer: Access, Query, and Object Capabilities (p2panda + Willow + Spritely)

- **Programme:** ID Project Research Fan-Out — Phase 1, Track C (`Refs #18437`)
- **Commissioning Prompt:** `doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md` §0, §Phase 1 Track C
- **Target Repo Path:** `doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`
- **Date (UTC):** `2026-12-02`
- **Verified `developing-today/code` `main` Baseline:** `0625e277cef41951ba1d3726fc46472178cf781f` (read-only via GitHub REST API; Phase 0 inventory baseline `IDEA-0001..IDEA-0457` from PR `#18442`)
- **Existing ID Book Chapters Built Upon (No Duplication):**
  - `pkgs/id/book/research/graph.md` (triple records, SPO/POS/OSP redb index, Falcor sketch, Atlas boundary, CRDT B14 matrix)
  - `pkgs/id/book/research/research-graph.md` (offline working sets, B09 implicit-trust metadata leak question, attributed support for derived facts)
  - `pkgs/id/book/research/research-authority.md` (graph space delegation, agent delegation, B02/B17/B18/B19/B28, 4-phase retry contract)
  - `pkgs/id/book/research/federation.md` (iroh `1.4.1`, B13/OCapN evidence boundary, `#5814` adapter conformance)
  - `pkgs/id/book/research/research-provenance.md` (Cambria read projections, equal-schema `succeeds` edges, CALM frontier honesty)
  - `pkgs/id/book/research/research-discovery-search.md` (filter-before-ranking oracle, BM25 leakage fixture, Atlas vector isolation)
  - `pkgs/id/book/research/scale.md` (measured 1×/10× world RSS, journal append ceiling, 256-capability default)

---

## Executive Summary

ID's `main` codebase (`0625e277`) already possesses a surprisingly rich set of graph, event-log, and capability primitives — including a live `p2panda-core`/`p2panda-auth`/`p2panda-sync`/`p2panda-encryption` event spine (`pkgs/id/Cargo.toml:172-184`), deterministic-CBOR signed triple records (`id-core/src/graph/record.rs`), a redb `SPO`/`POS`/`OSP` index (`id-store/src/graph_index.rs`), signed graph delegation chains (`id-core/src/graph/delegation.rs`), and purity-checked world capabilities (`id-caps`). Yet **four critical architectural discontinuities** prevent ID from serving both effortless local-first P2P worlds and multi-terabyte, thousand-user shared graphs:

1. **Four Disconnected Graph & Access Silos:** The signed triple matcher (`id-core/src/graph/query.rs:450-474`) performs an in-memory `O(|visible|^k)` nested-loop scan over a materialized `Snapshot` with an **offset cursor** (`after: u64`, `cursor.rs:44`) that expires on every write and is **not wired** to `GraphIndex`'s keyset-paginated redb tables (`graph_index.rs:588-637`). Meanwhile `NavGraph` (`navigation.rs`) hardcodes 8 node kinds and 8 edge kinds in memory with cursors that omit `policy_epoch` (`navigation.rs:439-481`), `StreamSubscription` (`stream_subscribe.rs`) is poll-only over linear byte streams, and `id-web`'s D5 radial graph (`id-web/src/default_home/graph.rs`) uses a separate JSON/string-ACL `D5Dataset`.
2. **No Live Query Subscriptions or Safe External Graph Mutation Surface:** Apps cannot subscribe to a graph query and receive incremental `+Insert`/`-Retract`/`~Update` deltas with backpressure and causal resume watermarks, nor do external tools, other apps, or non-ID agents have a unified capability-scoped mutation pipeline that routes through `AppendAdmission` (`id-events/src/graph_admission.rs`) and `WriterSet` views (`IDEA-0005`, `IDEA-0008`).
3. **Query-Layer Side Channels & Unresolved Multi-Language Surface (`#10236`):** While `#5909` (`IDEA-0003`) and `#7612` (`IDEA-0015`) lay strong groundwork, `query.rs:442` still returns a distinguishable `UnauthorizedGraph` error, `query.rs:461` counts scanned steps in a way that can reveal hidden-row density if applied over unfiltered indexes, and neither recursive reachability (Datalog) nor bounded UI hydration (Falcor path sets) shares one capability-pushed intermediate representation (IR).
4. **Ununified P2P OCAP Stack:** `p2panda` (already in `pkgs/id`), **Willow + Meadowcap + WGPS/Confidential Sync** (`willowprotocol.org`), and **Spritely Goblins / CapTP / OCapN** (`ocapn/ocapn`) solve **strictly orthogonal** problems — append-only causal logs & group crypto (`p2panda`), 3D area capabilities + prefix deletion + confidential range sync (`Willow/Meadowcap/WGPS`), and live network-transparent object references + promise pipelining + certified 3-party handoffs (`CapTP/OCapN`). Trying to force any one of them to replace the others causes severe impedance mismatch; composing them in a clean 5-layer stack over `iroh 1.x` gives ID unified, offline-verifiable, zero-central-server OCAP semantics that scale horizontally to hub/cluster deployments.

This document specifies: (1) a concrete graph-access upgrade (live delta subscriptions with shared DBSP/predicate-indexed fan-out, external typed mutations, Cambria schema evolution, secondary covering indexes, and policy-bound keyset cursors); (2) a unified `GraphQueryIR` uniting Falcor path-sets, bounded stratified Datalog, and SQL/PGQ under formally stated zero-leak capability-pushdown invariants; (3) an end-to-end layered interop architecture combining `p2panda`, `Willow/Meadowcap/WGPS`, `Spritely/OCapN`, and ID's `id-caps`/`iroh` spine, with exact mint/attenuate/delegate/revoke mechanics and per-transport wire encodings; (4) non-ID gateway capability contracts (REST agents, ActivityPub/Fediverse servers, plain web browsers); and (5) explicit proofs and measurement plans showing parity from a single laptop + friend iroh ticket up to multi-TB, thousand-user hubs.

---

## 1. Graph Access Improvements: Today on `main` vs. Target at Scale

### 1.1 Empirical Codebase Audit (`main` @ `0625e277`)

Inspecting `developing-today/code` `main` reveals four partially built, unconnected graph and event-access subsystems:

| Subsystem & Verified Source Path                                                                                                                                                                                                                                                                                                                | What Works Today                                                                                                                                                                                                                                                                                                                                                                                                                      | Exact Pain Points & Scaling/Security Cliffs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Signed Triple Records & In-Memory Matcher**<br>`pkgs/id/crates/id-core/src/graph/record.rs` (430 L)<br>`pkgs/id/crates/id-core/src/graph/term.rs`<br>`pkgs/id/crates/id-core/src/graph/query.rs` (516 L)<br>`pkgs/id/crates/id-core/src/graph/cursor.rs` (89 L)                                                                               | Canonical-CBOR `GraphRecord` (`v = 1`, `MAX_TRIPLES = 4096`, `record.rs:52-61`), BLAKE3 `EnvelopeId`, non-RDF typed-byte `Term` (`[0, tag, bytes]`, `[1, profile, digest]`, `[2, profile, digest]`, `term.rs:14-18`), deterministic total order, step budget (`Profile::INITIAL.max_steps = 1_000_000`, `query.rs:58-62`), `GraphReadPolicy::may_read`.                                                                               | (1) `Snapshot::new` (`query.rs:180-199`) loads **all** assertions into a `Vec`, sorts twice, and hashes every assertion ID for `Frontier` — impossible at TB scale. (2) `query::run` (`query.rs:450-474`) runs an in-memory `O(                                                                                                                                                                                                                                                                                                                                                    | visible | ^k)`nested-loop join (up to`MAX_PATTERNS = 8`) completely disconnected from `GraphIndex`. (3) `Cursor` (`cursor.rs:5-47`) is an **offset** (`after: u64`), recomputing all matching rows up to `partial.len()`before`.skip(start).take(end - start)` (`query.rs:480-485`) and expiring with `CursorError::Expired` on any write to any graph in the snapshot. (4) No subscriptions, recursion, ordering, or aggregation. |
| **Redb Triple Index**<br>`pkgs/id/crates/id-store/src/graph_index.rs` (673 L)                                                                                                                                                                                                                                                                   | Derived `SPO`, `POS`, `OSP` redb tables keyed by `(graph, a, b, c, record, index)` via `id_core::tuple` (`L49-51`, `L279-289`), prefix planner `plan()` (`L343-365`), real keyset `Continuation` cursors (`Bound::Excluded`, `L604-630`, `ROW_CEILING = 1_000`), XOR-BLAKE3 integrity check (`verify`, `L646-672`).                                                                                                                   | (1) Single-pattern fixed-graph scan only — no multi-pattern joins, no cross-graph index, no secondary property/time/type covering indexes. (2) Append-only (`append`, `L467-488`): **no incremental retraction/deletion** without full `rebuild()` (`L442-458`). (3) Zero capability check inside `scan()` (relies purely on caller). (4) No change-notification / delta feed hook on commit.                                                                                                                                                                                      |
| **Typed Navigation API (`#7612`)**<br>`pkgs/id/crates/id-core/src/graph/navigation.rs` (1,627 L)<br>`pkgs/id/crates/id-store/src/note_links.rs`                                                                                                                                                                                                 | Pure, store-agnostic `NavGraph` with `neighbors`, `backlinks`, `threads_for_object`, `history_for_object`, bounded `path` (`Bounds::default()`: `max_fanout = 1_000`, `max_results = 10_000`, `max_depth = 6`, `max_page_size = 100`, `L402-411`); deterministic `(created_at, id)` keyset order; explicit `Truncation` markers (`L427-432`); visibility predicate hiding inaccessible targets as `NavError::NotFound`.               | (1) Hardcoded closed enums: `NodeKind::ALL` (8 variants, `L51-81`) and `EdgeKind::ALL` (8 variants, `L107-138`) — new app object/link types require modifying `id-core`! (2) Full in-memory `BTreeMap<NodeId, Node>` + `Vec<Edge>` (`L258-264`) copied from stores per call. (3) **`NavCursor` (`L439-480`) encodes only `[1, request_digest, created_at, id]`** — it omits `snapshot_frontier` and `policy_epoch`, failing `IDEA-0238` (authority-bound cursor invalidation).                                                                                                     |
| **p2panda Event Spine, Streams & Web D5 Graph**<br>`pkgs/id/crates/id-store/src/chain.rs`<br>`pkgs/id/crates/id-store/src/stream_subscribe.rs` (949 L)<br>`pkgs/id/crates/id-store/src/read_authority.rs` (1,005 L)<br>`pkgs/id/crates/id-events/src/graph_admission.rs` (142 L)<br>`pkgs/id/crates/id-web/src/default_home/graph.rs` (1,038 L) | `Header<ChainExt>` (`DOMAIN_TAG = "id.events.v1"`, `MAX_AFTER = 32`, strict `AnyHeader::decode`, `chain.rs:36-41`); sequence+record-ID anti-equivocation `StreamCursor` (`stream_subscribe.rs:82-106`); 4-level `ReadAuthority` (`Object > UserDefault > ServerConfig > Public`, `read_authority.rs:115-138`); policy-rechecked `AppendAdmission` (`graph_admission.rs:63-115`); D5 polar layout (`default_home/graph.rs:1030-1038`). | (1) `StreamSubscription::poll` (`stream_subscribe.rs:26`) is pull/poll-only over a single linear chunk stream, not a reactive graph query subscription. (2) `default_home/graph.rs` serves a separate `D5Dataset` (`L24-52`) with string `readable_by` arrays over polling `GET/POST /api/graph*`, completely disconnected from `GraphIndex`, `GraphRecord`, and `id-events` (with hardcoded seed fixtures removed on the integration branch). (3) External apps/CLI/agents have no single graph write endpoint bridging `GraphRecord` + `AppendAdmission` + live watcher fan-out. |

### 1.2 Live Query Subscriptions with Incremental Deltas

To eliminate polling across web UIs, TUI/Bevy shells, Roc worlds, and peer bridges, ID introduces a first-class **Live Graph Query Subscription (`GraphSub v1`)** built on the `StreamCursor` anti-equivocation pattern (`id-store/src/stream_subscribe.rs:82-106`) and signed-multiset delta semantics (Z-sets from DBSP / Differential Dataflow).

#### Subscription Lifecycle State Machine

```text
  Client / App / Bridge                         Host Query Engine / Router
  ─────────────────────                         ──────────────────────────
  1. SubRegister {
       query_ir, cap_proof, writer_set,
       resume_watermark?, initial_credits,
       coalesce_ms?, max_delta_bytes
     } ───────────────────────────────────────► Verify cap_proof & policy_epoch;
                                                Check profile cost ceilings;
                                                Attach to shared view / routing bucket
                                                │
  2a. (Fresh or GapReset):                      │
     ◄─────────────────────────────────────────┤ SubSnapshotPage {
       sub_id, causal_watermark, policy_epoch,  │   rows[], next_cursor?, complete
       lease_expires_at                         │ } (streamed until complete=true)
                                                │
  2b. (Valid resume_watermark in retention):    │
     ◄─────────────────────────────────────────┤ SubResumed { from_watermark }
                                                │
  3. Steady-state incremental loop:             │
     ◄─────────────────────────────────────────┤ SubDeltaBatch {
       sub_id, seq, prev_batch_digest,          │   watermark: (frontier_vec, policy_epoch),
       ops: [ +Insert(row_key, values, prov)    │   credits_remaining
            | -Retract(row_key, prov_removed)   │
            | ~Update(row_key, old, new, prov)  │
            | Heartbeat(watermark) ]            │
     }                                          │
                                                │
  4. Backpressure & Lease Renewal:              │
     SubCredits { sub_id, +N } ───────────────► Replenish credit window
     SubRenewCap { sub_id, cap_proof' } ──────► Validate lease renewal / policy_epoch
                                                │
  5. Revocation / Policy Epoch Change / Overflow:
     ◄─────────────────────────────────────────┤ (a) Revoked scope items -> -Retract batch
                                                │     + PolicyEpochBump (if still authorized)
                                                │ (b) Whole-sub revoked -> SubTerminated(Revoked)
                                                │     (or uniform Unavailable under low-disclosure)
                                                │ (c) Slow consumer overflows ring ->
                                                │     SubGapReset { required_snapshot: true }
```

**Core Guarantees:**

- **Causal Watermark (`CausalWatermark`):** Never uses wall-clock timestamps as resume points (preserving `stream_subscribe.rs:16`). A watermark is the tuple `(store_epoch_u64, log_seq_u64, prev_delta_digest: [u8; 32], policy_epoch_u64)` on a single node/shard, or a bounded frontier vector (capped at `MAX_AFTER = 32` per `IDEA-0198`) across multi-writer P2P logs. Presenting a `prev_delta_digest` that disagrees with the log at `log_seq` fails closed with `SubError::CursorMismatch` (equivocation detection).
- **Attributed-Support Retractions (`research-graph.md:25`):** Each materialized row/edge tracks its multiset weight $w \in \mathbb{Z}$ and its set of visible supporting `(EnvelopeId, triple_index)` assertions. If two signed assertions support the same projected edge and one is retracted (or its author leaves the subscriber's `WriterSet`), the engine emits `~Update` (provenance set shrunk) rather than falsely deleting the edge; only when visible support count reaches `0` (or the caller loses capability access to the object/graph) does the engine emit `-Retract`!
- **Credit-Based Backpressure & Coalescing:** Every subscriber grants explicit batch credits (`initial_credits`, replenished via `SubCredits`), matching ID's serve-proxy mux-credit discipline (`#14918`). If a subscriber stalls (`credits == 0`), the host buffers deltas up to a bounded per-subscriber ring (e.g., 256 KB or 1,000 deltas) with optional key-coalescing (`+Insert(k)` followed by `-Retract(k)` cancels in-ring to $\emptyset$); exceeding the ring emits `SubGapReset` rather than dropping deltas silently (explicitly avoiding the silent drop pitfall documented in `id-sync/src/log_sync.rs:21` for `tokio::sync::broadcast`) or triggering OOM.

#### Fan-Out Sharing Across 100s–1,000s Concurrent Subscribers

Evaluating $S = 1{,}000$ independent live queries on every graph commit wastes CPU and memory. Track C recommends a **two-tier incremental engine** strictly partitioned by security boundary:

1. **Tier 1 — Predicate-Indexed Delta Router (Fast Path, O(1) to O(log M) per write):**
   - Covers ~80–90% of interactive app queries `[Speculation]`: single-triple patterns, node neighborhood/backlink watches (`#7612`), board/chat timelines, and tag streams.
   - Maintain an in-memory inverted subscription index keyed by `(LogicalGraphId, PredicateTerm)` and `(LogicalGraphId, SubjectTerm)` / `(LogicalGraphId, ObjectTerm)`. On each admitted `GraphRecord` commit (or retraction), look up only matching subscription buckets, evaluate per-subscriber capability & `WriterSet` visibility, and enqueue deltas into per-subscriber credit queues.
2. **Tier 2 — Shared Incremental View Maintenance via DBSP / Differential Dataflow (Multi-Hop Joins, Datalog & Aggregations):**
   - **Verified Rust Ecosystem (as of `2026-12-02`):**
     - **`dbsp` (`v0.394.0`, `feldera/feldera`, Budiu et al., VLDB 2023, arXiv `2203.16684`):** Models streams of database changes as Z-sets (maps from tuples to integer weights $\mathbb{Z}$), mathematically proving that any relational/Datalog/recursive query $Q$ can be automatically differentiated into an incremental circuit $Q^\Delta = D \circ Q \circ I$ running in time proportional to $|\Delta|$ rather than $|D|$, with explicit support for recursive fixpoints, aggregates, and nested streams.
     - **`differential-dataflow` (`v0.26.1`, `TimelyDataflow/differential-dataflow`, McSherry et al., CIDR 2013):** Supports multi-dimensional partially ordered timestamps (natural fit for causal DAGs / `(content_epoch, policy_epoch)` pairs!) and shared **Arrangements** (indexed multiset traces reused across many dataflows without duplicating memory).
   - **Mandatory Security Partitioning Invariant for Shared Views:** Two subscribers $u_1, u_2$ MAY share a single materialized DBSP circuit / Differential Dataflow arrangement **if and only if** they share the exact same **Visibility Partition Key**:
     $$\text{VisKey}(u) = \text{BLAKE3}(\text{query\_digest} \;\|\; \text{writer\_set\_id} \;\|\; \text{cap\_scope\_canonical\_digest} \;\|\; \text{policy\_epoch})$$
     Public/community views (e.g., 1,000 spectators watching a public chess tournament, phpBB board, or shared world lobby) collapse onto **1 shared circuit** ($O(1)$ incremental compute + $O(S)$ cheap serialized-delta fan-out). Private/per-user views get isolated per-scope circuits (or push down per-user filters at the leaf before joining) so private rows NEVER co-mingle in shared intermediate state or arrangements.

### 1.3 External Creation of Objects, Entities, and Links (Outside an App)

A core promise of ID (`IDEA-0029`, `#13880`, `PROMPT.md` §Track C) is that **data belongs to the graph, not to one walled-garden app**: a CLI script, a backup importer, another Roc app, or an authorized agent must be able to create typed objects, entities, and cross-app links that watching apps immediately observe.

```text
  External Creator (CLI / Other App / Agent / Peer Sync)
     │
     │  1. Construct canonical GraphRecord (id-core/src/graph/record.rs)
     │     + SchemaTag + Entity/Link triples + source_record provenance
     │     + Sign Envelope (Ed25519) + attach WriteCap (Meadowcap / DelegationSet)
     ▼
  ┌─────────────────────────────────────────────────────────────────────┐
  │  Unified Graph Mutation & Admission Gate (IDEA-0006 / IDEA-0007)   │
  │  Step 1: Verify canonical CBOR & Ed25519 signature (strict)        │
  │  Step 2: Verify WriteCap (space, typed path, schema, time, epoch)  │
  │          + world/host ceiling + quota charge (id-caps)             │
  │  Step 3: Validate against Versioned Schema Registry (IDEA-0243)    │
  │          (strict known fields; preserve unknown typed-byte exts)   │
  │  Step 4: Route by space admission mode:                            │
  │          • Communal / Own Subspace -> Direct durable append        │
  │          • Owned / Open Space -> AppendAdmission::submit -> Accept │
  │          • Owned / Moderated -> AppendAdmission Pending Queue      │
  └──────────────────────────────┬──────────────────────────────────────┘
                                 │ Atomic commit (redb / SQLite / WAL)
                                 ▼
  ┌─────────────────────────────────────────────────────────────────────┐
  │  Post-Commit Projection & Fan-Out Pipeline                          │
  │  • Update GraphIndex (SPO/POS/OSP + Secondary Indexes)              │
  │  • Advance CausalWatermark + Durable Outbox (#10214)                │
  │  • Re-evaluate WriterSet projections (IDEA-0005 / IDEA-0008)        │
  │  • Emit +Insert / ~Update deltas to matching GraphSub subscribers   │
  └─────────────────────────────────────────────────────────────────────┘
```

**How Safety & Decoupling Hold Simultaneously:**

1. **No Raw App-Internal Mutation:** External callers never mutate an app's private WASM heap or SQLite tables directly. They submit signed `GraphRecord` envelopes (`id-core/src/graph/record.rs:360-387`) carrying an explicit write capability scoped to `(space, path_prefix, allowed_schema_tags, allowed_edge_predicates, Append|Edit)`. Cross-world writes remain an explicit named operation (`IDEA-0086`).
2. **Accept-All Storage vs. Writer-Set Visibility (`IDEA-0005`, `IDEA-0008`):** When an external tool or friend creates a link pointing _at_ an app's object (e.g., an external annotation tool linking a sticky note to a chess match record), it writes into its own authorized subspace (`communal` namespace) or submits to the target space's `AppendAdmission` queue (`id-events/src/graph_admission.rs:63-95`, enforcing idempotency keys and policy-epoch CAS fencing). Watching apps subscribe to `(target_object, predicate, writer_set = user_trusted_view)` — they automatically see links from writers they trust, ignore spam from untrusted writers without storage refusal, and receive live notifications via `GraphSub` without hard-coding knowledge of the external tool!
3. **Reconstruction Is Admission (`IDEA-0006`):** Every externally created object carries its complete signed envelope, schema version tag, and `source_record` lineage so any peer or hub can independently verify and reconstruct it without trusting the submitting client or bridge.

### 1.4 Schema & Type Evolution, Secondary Covering Indexes, and TB-Scale Pagination

#### Open Typed Schema Evolution (Removing `NavGraph`'s Closed 8-Variant Bottleneck)

- **Open Content-Addressed / Versioned Type Tags:** Replace `navigation.rs:51-138`'s closed 8-variant `NodeKind`/`EdgeKind` enums in the core graph layer with an open **Versioned Schema Registry (`IDEA-0243`)** backed by `id-core/src/graph/term.rs`'s extensible typed-byte terms (`[0, type_tag: u64, bytes]`):
  - Core primitives reserve low numeric tags (`1 = id/relation-name`, `237 = ed25519-pk`, etc.); application schemas identify types by `(schema_id: ContentId, major: u32, minor: u32)` or canonical namespaced type IRIs (`id/type/note/v1`, `id/type/app-result/v1`, `id/edge/succeeds/v1`).
  - `NavGraph` v1's 8 node/edge kinds become a **compiled schema profile** (`id/profile/nav-v1`) rather than a hard Rust enum ceiling, allowing any new app (Notion blocks, Jira DAGs, spreadsheets, user-asset manifests, ActivityPub objects) to declare typed nodes and allowed `(from_type, edge_type, to_type)` constraints declaratively in the graph.
- **Forward/Backward Compatibility via Cambria Read Projections (`IDEA-0148`, `research-provenance.md:27-29`):**
  - Preserve `id-core/src/graph/version.rs:73`'s strict **equal-schema `id/succeeds` rule** for ordinary version chains.
  - Additive minor evolution (`v1.0 -> v1.1`): unknown typed-byte fields and extension triples are preserved opaquely (`term.rs:23`, never stripped on round-trip); readers project only fields they understand with explicit distinction among _unset_, _explicit null_, and _signed retraction_ (`graph.md:29`).
  - Breaking major evolution (`v1 -> v2`): register a deterministic **Cambria lens** (`(source_schema, dest_schema, transform_digest)`) in the schema registry — readers on `v2` project `v1` records on read without re-signing historical bytes, and explicit migrations emit a separately identified `v2` signed derivative linked via `source_record` + `id/migrated-from` provenance.

#### Secondary, Composite & Retraction Indexes Beyond `SPO`/`POS`/`OSP`

`id-store/src/graph_index.rs` currently maintains only three `()`-valued key tables (`graph_spo`, `graph_pos`, `graph_osp`) and lacks incremental retractions. At multi-TB scale, add four derived, rebuildable index families (all strictly secondary — signed `GraphRecord` envelopes remain sole authority):

| Index Table / Structure                                            | Composite Key Layout (via `id_core::tuple`)                                                                  | Workload Accelerated                                                                                                                        |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------- |
| **`graph_spo` / `graph_pos` / `graph_osp`** _(existing, upgraded)_ | `(graph, a, b, c, record, idx)` + live-state value byte (`Active` vs tombstoned in `graph_retractions`)      | All 8 triple-pattern bound/unbound combinations without scan filtering (`graph_index.rs:343-358`).                                          |
| **`graph_type_time` (Covering Secondary Index)**                   | `(graph, type_tag, created_or_seq_u64, subject_id, record, idx) -> projected_summary_cbor`                   | Fast time-ordered feeds, board/chat timelines, recent-items queries without hydrating full envelopes.                                       |
| **`graph_author_seq` (Writer-Set Index)**                          | `(graph, author_pk_32, seq_u64, record, idx)`                                                                | O(1) prefix seek per trusted author for `WriterSet` view evaluation (`IDEA-0005`/`0008`) and incremental sync checkpoints.                  |
| **`graph_willow_3d` (3D Coordinate Index)**                        | `(namespace_id, subspace_id, path_bytes, timestamp_be64, record) -> (payload_digest, payload_len, auth_ref)` | Direct Willow prefix pruning, Meadowcap 3D area queries, and WGPS 3D Range-Based Set Reconciliation (see §3).                               |
| **`graph_retractions` (Incremental Tombstone Log)**                | `(graph, target_record, target_idx, retraction_record)`                                                      | Enables $O(1)$ incremental retraction/supersession/deletion in `GraphIndex` and live DBSP `-1` deltas without full `GraphIndex::rebuild()`! |

#### Deterministic Keyset Pagination at TB Scale (`KeysetCursorV2`)

Replace `id-core/src/graph/cursor.rs`'s $O(N)$ offset (`after: u64`) AND patch `navigation.rs:439-480`'s policy-blind `NavCursor` with one unified, **authority-bound keyset cursor**:

```text
KeysetCursorV2 (canonical CBOR, optionally AEAD-sealed with host-local rotating cursor key):
  [
    version:         2,
    query_digest:    bstr(32),   // BLAKE3("id/graph-query/v2", canonical_ir + sort_spec)
    snapshot_anchor: bstr(32),   // MVCC snapshot frontier or monotonic read-epoch ID
    policy_epoch:    uint,       // Monotonic authority/revocation epoch of serving node
    cap_scope_hash:  bstr(32),   // BLAKE3 of caller's effective capability scope + writer_set
    last_sort_key:   [Term...],  // Exact last returned ORDER BY key tuple
    last_tie_id:     (bstr(32), uint) // (EnvelopeId, triple_index) for strict total order
  ]
```

- **Zero `OFFSET` Blowup:** Resumes via B-tree `Bound::Excluded((last_sort_key, last_tie_id))` in $O(\log N + \text{page\_size})$ regardless of whether the cursor is on page 1 or page 100,000 of a 10 TB table.
- **Stable Under Concurrent Writes:** Because the sort key ends with `(EnvelopeId, triple_index)` (a strict total order) and seeks strictly after `last_tie_id`, concurrent inserts before the cursor never cause duplicate rows, and concurrent deletes before the cursor never skip rows (`navigation.rs:21-24`).
- **Fail-Closed Authority Invalidation (`IDEA-0238`):** If the caller's `policy_epoch` or `cap_scope_hash` changes between pages (e.g., removed from a group or capability narrowed), the server rejects the cursor immediately (`CursorPolicyChanged` under normal disclosure, or uniform reset under low disclosure) before touching storage.

---

## 2. Query Languages & Zero-Leak Capability-Filtered Evaluation

### 2.1 One Canonical Typed IR (`GraphQueryIR`), Three Composable Surfaces (`#10236`)

Issue `#10236` (`IDEA-0229`, _"Evaluate query-language options without selecting one by default"_) and `#5909` (`IDEA-0003`, `doc/2026-11-08_decision_id5909_sql_pgq_capability.md`) establish a decisive architectural rule: **ID's core query boundary MUST remain a typed, backend-independent, bounded intermediate representation — NOT a single mandatory string parser.** Building on `id-core/src/graph/query.rs` (`TriplePattern`), Track C extends the core IR (`GraphQueryIR v1`) with bounded recursion, path hydration, explicit sort/keyset pagination, and live delta modes, then lowers **three complementary query surfaces** onto that single capability-enforced engine:

| Query Surface                                                                  | Primary Workload Fit                                                                                                                                 | Expressivity & Recursion                                                                                                                                                                     | Capability Pushdown & Cost Safety                                                                                                                                                                                                            | Local `redb` vs. Hosted SQL/libSQL Execution                                                                                                                                             | Ecosystem / Crate Reality (Verified `2026-12-02`)                                                                                                                                                                                           |
| ------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. `GraphQueryIR` Core (Typed Conjunctive + Bounded Path/Fixpoint IR)**      | Machine API, Roc guest ABI, cross-node federated queries (`B17`), live subscriptions                                                                 | Conjunctive triple patterns, scalar filters, bounded fixpoints (`max_hops`, `max_strata`), explicit keyset `ORDER BY`, `LIMIT`, optional `COUNT`/`SUM` over authorized view                  | **Native** — canonical CBOR digest (`query.rs:337`), static step/memory/depth bounds checked pre-execution                                                                                                                                   | Native Rust evaluator over `GraphIndex` (`redb`) + translated parameterized SQL/CTEs on SQLite/libSQL/Postgres                                                                           | Extends existing `id-core/src/graph/query.rs` & `id-store/src/graph_index.rs` directly                                                                                                                                                      |
| **2. Falcor-Style Path-Set Surface (`IDEA-0015`, `#7612`, `IDEA-0445`)**       | Interactive UIs (Obsidian graph, boards, default-view, Roc/WASM apps) fetching exact bounded subgraphs with caching & deduplication                  | Path expressions (`["boards", id, "posts", {from:0, to:19}, ["title", "author", "$ref"]]`), JSON Graph canonical references, batched multi-path coalescing; **no arbitrary joins/recursion** | **Excellent** — every path segment maps to an explicit typed relation hop with per-hop fan-out/depth caps (`navigation.rs:391-411`); negative hits & references scoped strictly to caller's authority (`graph.md:23`)                        | Compiles each path segment to `GraphQueryIR` index lookups + client-side authority-scoped JSON Graph cache                                                                               | `Netflix/falcor` (JS reference); **no mature general-purpose Rust Falcor router crate exists on crates.io** (`falcorn-*` are unrelated WSGI/ASGI crates). Implement a lean Rust path-set lowerer directly over `NavGraph` + `GraphQueryIR`! |
| **3. Bounded Stratified Datalog**                                              | Recursive graph traversal (`succeeds*`, `contains*`, `delegates_to*`, dependency DAGs, group-nesting, moderation/trust derivation, rule-based views) | Declarative Horn clauses, **recursive transitive closure**, multi-way joins, stratified negation (`not p(x)` strictly over visible base relations), lattice/semi-naive evaluation            | **High (when bounded)** — semi-naive evaluation over capability-scoped base relations $R_C$ with hard caps `(max_strata <= 4, max_iterations <= 32, max_derived_tuples, max_steps)`; **rejects unstratified negation & unbounded recursion** | In-process semi-naive Rust evaluator (`redb` index lookups) + DBSP (`dbsp v0.394.0`) for live incremental Datalog views; compiles to `WITH RECURSIVE` CTEs on SQLite/libSQL/Postgres     | **`ascent v0.8.1`** (929k downloads, macro-based Rust Datalog for compile-time host rules), **`cozo v0.7.6`** (embedded Datalog graph DB, reference design), **`dbsp v0.394.0`** (runtime incremental Datalog/SQL IVM)                      |
| **4. SQL/PGQ Capability Profile (`IDEA-0003`, `#5909`, ISO/IEC 9075-16:2023)** | External BI/analytics tools, developers familiar with SQL, relational-backend pushdown (`#10175` Postgres adapter)                                   | `GRAPH_TABLE (g MATCH (a:Note)-[e:References]->{1,3}(b:Note) WHERE ... COLUMNS (...))` — bounded fixed-hop patterns; **unbounded Kleene `*` / shortest-path rejected in v1 per `#5909`**     | **Conditional** — MUST be parsed strictly into `GraphQueryIR` (never raw SQL pass-through!) with sensitivity classification (`#5817`) and typed `Unsupported` rejection on unimplemented clauses                                             | Neither SQLite, libSQL, nor `redb` has native SQL/PGQ (`decision_id5909`); PostgreSQL 19 dev docs serve as reference; lower supported subset to `GraphQueryIR` or parameterized SQL/CTEs | ISO/IEC 9075-16:2023 [Bibliographic reference; full ISO PDF paywalled]; PostgreSQL 19 SQL/PGQ reference noted in `doc/2026-11-08_decision_id5909_sql_pgq_capability.md`                                                                     |

**Architectural Recommendation for `#10236` & `#7612`:**

1. Adopt **Falcor-style path-sets** as the primary **application/UI hydration surface** (implementing a small, zero-external-dep Rust path-set lowerer over `GraphQueryIR` and `NavGraph` — closing `IDEA-0445` with concrete evidence that no production Rust Falcor crate exists).
2. Adopt **Bounded Stratified Datalog** (expressed structurally in `GraphQueryIR` rules, with an optional human-readable text syntax adapter) as the **recursive traversal & view-definition surface** — because neither Falcor nor v1 `#5909` SQL/PGQ handles transitive closure (`succeeds*`, group-hierarchy expansion, DAG ancestor walks, recursive dependency graphs) cleanly, whereas Datalog aligns mathematically with both **CALM monotonicity** (`research-provenance.md:39`) and **DBSP incremental view maintenance**!
3. Keep **SQL/PGQ** as an optional, strictly capability-gated **relational adapter profile** (`IDEA-0003`, `#10175`) that lowers its bounded `MATCH` subset into `GraphQueryIR` and rejects unsupported clauses with structured `Unsupported` errors.

### 2.2 Zero-Leak Capability-Filtered Query Evaluation (Formal Safety Invariants)

A query engine is one of the easiest places to accidentally break object-capability security: even if every returned row is authorized, joins, aggregates, rankings, error codes, step budgets, and pagination cursors can leak the existence, count, or values of unauthorized records.

#### Formal Non-Interference Invariant (Paired-World Indistinguishability)

Let $\mathcal{D}$ be the set of all admitted assertions in a store, $C$ be a caller's verified capability set (Meadowcap areas + `DelegationSet` grants + `ReadAuthority` + `WriterSet` view) at policy epoch $e$, and let $\text{Vis}(\mathcal{D}, C, e) \subseteq \mathcal{D}$ be the exact subset of assertions authorized for $(C, e)$.

> **Invariant NI-1 (Logical Non-Interference under Low-Disclosure Profile — extends `IDEA-0227`, `IDEA-0240`, `#13583`):**
> For any two database states $\mathcal{D}_1, \mathcal{D}_2$ such that $\text{Vis}(\mathcal{D}_1, C, e) = \text{Vis}(\mathcal{D}_2, C, e)$, and for every query $Q \in \text{GraphQueryIR}$ (conjunctive join, Falcor path-set, bounded Datalog fixpoint, aggregation, ordering, pagination continuation, or live subscription delta stream), the observable output tuple MUST be byte-for-byte identical:
> $$\text{Eval}(Q, \mathcal{D}_1, C, e) \equiv \text{Eval}(Q, \mathcal{D}_2, C, e)$$
> across **returned rows, row ordering, aggregate values (`COUNT`/`SUM`/`AVG`/`EXISTS`), truncation flags, `Cost.scanned` budget counters, pagination cursor bytes, and error variants**.

_(Note on physical side channels: NI-1 guarantees exact logical/protocol-level non-interference. Wall-clock execution timing and encrypted packet-size equivalence require independent constant-time/padding defenses and empirical measurement fixtures, per `research-graph.md:45` and `#13583`.)_

#### How Six Concrete Side-Channel Vectors Are Closed

| Attack / Leak Vector                                                  | How Naive Query Engines Leak                                                                                                                                                                                                                                                                                                  | Mandatory ID Enforcement Mechanism                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Existence Oracle via Error Codes**                               | Current `id-core/src/graph/query.rs:436-443` returns `QueryError::UnauthorizedGraph` when a pattern names an unreadable graph, distinguishing "graph exists, you lack access" from "graph does not exist" (empty result).                                                                                                     | Gate error differentiation strictly by **B18 `DisclosureProfile`** (`b18_query_privacy.rs`). Under `LowDisclosure` (default for remote/untrusted/agent callers), naming an inaccessible graph or object returns **uniform empty / `NotFound`** — identical to a nonexistent ID (matching `navigation.rs:33-35` & `read_authority.rs:204-205`). Explicit `UnauthorizedGraph` is permitted ONLY under owner/admin or explicitly configured `DiscloseWithheld` profiles.                                                                                                                                                                                                                                                                                                                                                                                                                 |
| **2. Post-Join / Post-Aggregate / Post-Limit Filtering**              | Running `JOIN`, `COUNT(*)`, `EXISTS(...)`, `ORDER BY ... LIMIT 10`, or vector `top-k` over raw tables and filtering afterward leaks hidden cardinality (`COUNT` inflated), causes short/empty top-k pages (`research-discovery-search.md:24`), or allows probing hidden fields via `WHERE secret_field = 'guess'`.            | **Mandatory Capability-View Pushdown BEFORE Any Relational/Graph Operator:** Compile every query $Q(\mathcal{D})$ into $Q(\sigma_{C,e}(\mathcal{D}))$ by injecting authorized `(namespace_id, subspace_id, path_prefix)` B-tree/Willow key-range bounds and `ReadAuthority`/`WriterSet` predicates at the **scan leaf operator** before any join, Datalog fixpoint rule, `GROUP BY`, `COUNT`/`SUM`/`EXISTS`, `ORDER BY`, or `LIMIT`.                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| **3. Step-Budget & `Cost.scanned` Density Oracle**                    | If the scan loop visits unauthorized rows and skips them while incrementing `scanned += 1` (`query.rs:461`), an attacker probing near `max_steps` can detect how many hidden rows exist in a prefix by observing whether `BudgetExceeded` triggers or how `Cost.scanned` changes!                                             | **Capability-Indexed Seek Partitioning:** Drive scans from the caller's authorized capability set (enumerating only authorized `(graph, subspace, path_prefix)` ranges in `GraphIndex` / `graph_willow_3d`). Where per-object `ReadAuthority` filtering must still occur within a shared graph, maintain separate **operator-internal DoS fuel** (never returned to caller) vs. **caller-visible `Cost.scanned`** counting ONLY authorized rows examined — or partition storage by visibility scope for strict `LowDisclosure` tenants!                                                                                                                                                                                                                                                                                                                                               |
| **4. Ranking & Statistical Leakage (`IDEA-0240`)**                    | Global SQLite FTS5 `bm25()` term frequencies (`atlas-core/src/filters.rs:303-316`) or shared DiskANN HNSW graphs let private documents shift the rank order of public hits (`research-discovery-search.md:28`).                                                                                                               | Strict-visibility profiles MUST use **per-scope/per-tenant lexical IDF tables & partitioned ANN indexes** (or exact authorized scan fallback on small scopes), verified by the paired-world "orchard/beacon + 20 private docs" regression oracle (`IDEA-0240`, `#13583`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| **5. Cursor Gap & Row-ID Leakage (`IDEA-0238`)**                      | Cursors embedding internal auto-increment row IDs (`rowid = 10` then `rowid = 500`) reveal 489 hidden rows; cursors without `policy_epoch` continue paging stale privileges after revocation (`navigation.rs:439-480`).                                                                                                       | `KeysetCursorV2` (§1.4) uses only **caller-visible sort keys + `(EnvelopeId, index)`**, binds `(policy_epoch, cap_scope_hash)`, and is authenticated/opaque via host-local AEAD (or MAC) so callers cannot forge or inspect hidden internals.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| **6. Missing / Redacted Intermediate Hops in Path Queries & Datalog** | Given `A -> H -> B` where `A` and `B` are visible to caller $C$, but intermediate node `H` (or edge `A -> H` or `H -> B`) is NOT visible: a naive Datalog rule `reachable(X, Y) :- edge(X, Z), reachable(Z, Y)` evaluated over raw edges derives `reachable(A, B)`, leaking the existence of a secret connection through `H`! | **Two-Mode Formal Hop Policy:**<br>• **Default — Fail-Closed Invisibility:** Base relation `edge_vis(X, P, Y)` requires `can_read(edge) ∧ can_read(X) ∧ can_read(Y)` (generalizing `note_links.rs`'s both-endpoints check!). Both Datalog semi-naive fixpoints and Falcor path traversals evaluate strictly over `edge_vis`: the path `A -> H -> B` is **severed**, `reachable(A, B)` is NOT derived, and `A`'s visible degree excludes `A -> H` (`research-discovery-search.md:26`, `research-provenance.md:23`).<br>• **Opt-In — Authorized Redacted Stubs:** ONLY when the space's B18 policy and the caller's explicit capability grant `disclose.intra_grant_stubs` (e.g., an authorized document containing an inline link to an ungranted attachment, `research-graph.md:35`), the path evaluator emits an opaque stub `{ "$redacted": true, "slot_token": BLAKE3(session_salt |     | grant_id |     | link_pos) }` carrying **zero** target ID, type, label, or hidden neighbor count, and refuses all further traversal past the stub. |

---

## 3. Deepened OCAP Interop Architecture: p2panda + Willow + Spritely + ID Spine

### 3.1 Verified Upstream Ecosystem & Crate Reality Check (`2026-12-02`)

Before wiring external protocols into ID's security spine, primary-source verification establishes exact maturity, crate versions, and dependency compatibility:

| Ecosystem                              | Verified Primary Source & Latest Crates (`2026-12-02`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Current Relationship to `developing-today/code` `main`                                                                                                                                                                                                                      | Honest Adoption Posture                                                                                                                                                                                                                                                                                                                                                                                  |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **p2panda**                            | `github.com/p2panda/p2panda` (`v0.8.2` released `2026-11-25`, MIT/Apache-2.0): `p2panda-core`, `p2panda-auth` (DAG group auth + strong-removal resolver, `Pull`/`Read`/`Write`/`Manage`), `p2panda-encryption` (2SM/DCGKA Data + Double Ratchet Message schemes, **not yet audited**), `p2panda-spaces` (nested multi-device group encryption), `p2panda-sync`, `p2panda-store`, `p2panda-blobs`, `p2panda-net`.                                                                                                                                                                                                                                                                                                   | **ALREADY IN `pkgs/id/Cargo.toml:172-184`!** (`dezren39/p2panda` fork rev `4a8a7ea4` + vendored `p2panda-sync` & `p2panda-encryption`), actively driving `id-store/src/chain.rs` (`Header<ChainExt>`), `id-sync/src/log_sync.rs`, and `id-groups/src/encryption/scheme.rs`. | **Keep & Upgrade Deliberately.** Keep p2panda as Layer 1 (author logs, causal DAG, group auth & DCGKA encryption). Track upstream `0.8.2` (`p2panda-spaces`) and require an external crypto audit before high-risk E2EE claims (`IDEA-0054`).                                                                                                                                                            |
| **Willow Protocol + Meadowcap + WGPS** | `willowprotocol.org/specs/`: **Data Model** (_Status: Final_), **Meadowcap** (_Status: Final as of `2025-11-21`_), **Willow'25** (_Proposal_, Ed25519 + WILLIAM3/Bab + `is_communal` LSB bit + Nose_XX), **Drop Format** (_offline archive with Bab slices_), **Confidential Sync / WGPS** (_Proposal — spec explicitly notes design paused while focusing on Willow Transport Protocol_).<br>Rust crates (`codeberg.org/worm-blossom/willow_rs`, MIT/Apache-2.0): `willow-data-model@0.8.0`, `meadowcap@0.6.0`, `willow25@0.7.12` (updated `2026-11-26`).<br>`github.com/n0-computer/iroh-willow` (`0.28.0` on GitHub / `0.0.1` on crates.io): pinned to **legacy `iroh 0.34`, `meadowcap 0.1.0`, `redb 2.0.0`**! | **Not yet integrated in `pkgs/id`.** `id-core/src/graph/delegation.rs` already implements typed-prefix signed delegation chains closely isomorphic to Meadowcap, and `id-sync` has 1D range sync (`event_store/sync.rs`) and `IDBUNDLE/1` (`id-core/src/idbundle.rs`).      | **Adopt Data Model + Meadowcap + WGPS Semantics; Do NOT Import Legacy `iroh-willow` Directly.** Because `iroh-willow` lags on `iroh 0.34`/`redb 2.0` while `pkgs/id` runs `iroh 1.x` + `redb 5.0`, either adopt `willow-data-model@0.8` + `meadowcap@0.6` behind an adapter OR implement Willow'25-compatible 3D Area / Meadowcap / WGPS PIO+3D-RBSR framing directly over ID's `iroh 1.x` `/id-sync/1`! |
| **Spritely Goblins / CapTP / OCapN**   | `github.com/ocapn/ocapn` (Apache-2.0, pre-standardization living drafts): `CapTP Specification.md` (`op:start-session` + Crossed Hellos, `op:deliver`/`deliver-only`, `desc:answer` promise pipelining, `op:listen`, `op:gc-exports`/`gc-answers`, `desc:handoff-give`/`handoff-receive`), `Locators.md` (`ocapn://<designator>.<transport>/s/<swiss-num>`), `Netlayers.md` (Tor `onion` port `9045`, Noise).<br>Rust crates: `ocapn-syrup@0.2.0`, **`glowcap@0.1.9`** (`github.com/glowcap-org/glowcap`, Zig + C-ABI + Rust bindings, updated `2026-11-27`, alpha, unaudited).                                                                                                                                    | **Tracked as watched candidate (`IDEA-0023`, `IDEA-0064`, `IDEA-0313`, `B13-research-ocapn.md`).** `id-core/src/petname.rs` already implements Stiegler local petnames; `federation.md:76-84` sets exact B13 verification criteria.                                         | **Adopt OCapN-Inspired Semantics Natively in Rust; Optional Wire Bridge.** Implement session-local live refs, promise pipelining, SturdyRef redemption (wrapping signed ID/Meadowcap caps), and certified 3-party handoffs over ID's `iroh`/canonical framing first; keep `Syrup`/OCapN wire compatibility behind an opt-in bridge adapter until OCapN 1.0 freezes (`federation.md:84`).                 |

### 3.2 End-to-End Layered Interop Architecture

The key architectural insight of Track C is **strict separation of concerns**: each technology owns the exact layer where its mathematical primitive is unmatched, connected by narrow, verifiable interfaces:

```text
╔══════════════════════════════════════════════════════════════════════════════════════╗
║ LAYER 4 — LIVE OBJECT CAPABILITIES, PROMISE PIPELINING & NAMING (Spritely / OCapN)   ║
║  • Live session handles: WorldFacet, LiveQuerySubHandle, ProviderHandle, ModFacet    ║
║  • Promise pipelining (op:deliver + desc:answer -> 1 RTT over Tor / WAN / Relay)     ║
║  • Certified 3-party handoffs (desc:handoff-give / handoff-receive -> A introduces   ║
║    B to C's world/sub without proxying); op:gc-exports / op:gc-answers               ║
║  • SturdyRefs (ocapn://<id>.<net>/s/<cap-commit>) -> redeem signed Layer 2/3 caps    ║
║  • Local Petnames (id-core/src/petname.rs) + Shared Edgenames (Spritely)             ║
╠══════════════════════════════════════════════════════════════════════════════════════╣
║ LAYER 3 — GRAPH QUERY, LIVE IVM & RUNTIME POLICY SPINE (id-core/graph + id-caps)     ║
║  • Signed GraphRecord triples (CBOR) + GraphIndex (SPO/POS/OSP + secondary + tombs)  ║
║  • Unified GraphQueryIR (Falcor Path-Sets + Bounded Stratified Datalog + SQL/PGQ)    ║
║  • Live GraphSub engine (Predicate Router + Visibility-Partitioned DBSP/DiffFlow)    ║
║  • WriterSet views (IDEA-0005/0008), ReadAuthority, B18 disclosure, id-caps ceilings ║
║    & Purity Algebra (Pure..Gatherer, Embed isolation vs Integrate union)             ║
╠══════════════════════════════════════════════════════════════════════════════════════╣
║ LAYER 2 — 3D CAPABILITY STORAGE, PRUNING & CONFIDENTIAL SYNC (Willow+Meadowcap+WGPS) ║
║  • 3D Coordinates: (NamespaceId=SpacePk, SubspaceId=AuthorPk, Path=TypedSegs, Time)  ║
║  • Meadowcap capabilities: CommunalCapability (user-owned subspaces) &               ║
║    OwnedCapability (moderated worlds/hubs), monotone 3D Area + Mode attenuation      ║
║  • Prefix pruning (overwrite older prefix for erasure/residency #2091 / IDEA-0020)   ║
║  • WGPS / Confidential Sync over /id-sync/1 (IDEA-0013):                             ║
║      - Private Interest Overlap (PIO: PioBindHash -> PioAnnounceOverlap ->           ║
║        PioBindReadCapability) solving IDEA-0112 metadata leakage!                    ║
║      - 3D Range-Based Set Reconciliation (3D-RBSR) integrated with 3.5% LogSync      ║
║        crossover (id-core/src/sync_method.rs) + verified Bab/Bao blob streaming      ║
║  • Willow Drop Format <-> IDBUNDLE/1 offline verifiable sneakernet archives          ║
╠══════════════════════════════════════════════════════════════════════════════════════╣
║ LAYER 1 — CAUSAL OPERATION LOGS, GROUP AUTH & E2EE (p2panda + id-store + id-groups)  ║
║  • p2panda-core Header<ChainExt>: per-author signed chains (seq_num, backlink,       ║
║    after causal frontier <= 32, fork proofs, strict AnyHeader::decode)               ║
║  • p2panda-auth: decentralized group membership DAG (Pull/Read/Write/Manage) +       ║
║    strong-removal conflict resolver for concurrent admin removals                    ║
║  • p2panda-encryption (DCGKA DataScheme + Double Ratchet) & p2panda-spaces:          ║
║    multi-device group key agreement, PCS key rotation on removal, recent:N welcome   ║
║  • Plural store ports (IDEA-0014): redb, SQLite/Turso/D1, Parquet/S3, iroh-blobs     ║
╠══════════════════════════════════════════════════════════════════════════════════════╣
║ LAYER 0 — TRANSPORT & NETLAYER SPINE (iroh 1.x QUIC + Multi-Transport #5674/#5812)   ║
║  • iroh 1.x QUIC (/id-sync/1, /id-captp/1, iroh-blobs), mDNS LAN, pkarr/DHT          ║
║  • HTTP/REST/WebSocket (RFC 9421 / RFC 9449 DPoP), Tor Onion (port 9045), Noise,     ║
║    SSH/Telnet/Gopher/Gemini, Email/USB IDBUNDLE. Identity NEVER grants authority!    ║
╚══════════════════════════════════════════════════════════════════════════════════════╝
```

#### Exact Data-Flow & Mapping Between Layers (Resolving Impedance Mismatches)

1. **Mapping `p2panda` Logs onto Willow's 3D Coordinate Space (`Layer 1 <-> Layer 2`):**
   - Willow is a **last-write-wins + prefix-pruning state-based CRDT** (`Entry { namespace_id, subspace_id, path, timestamp, payload_length, payload_digest }`, `willowprotocol.org/specs/data-model`), whereas ID's graph and `p2panda` are **append-only signed causal history** where concurrent forks MUST remain visible (`version.rs:18-20`)!
   - **Solution — Dual Path-Conventions Inside Willow:**
     - **Immutable / Append-Only Graph Records & p2panda Ops:** Placed at unique, non-colliding Willow paths `["ops", author_hex, seq_be_hex, op_hash_prefix]` (or `["graph", graph_id_hex, "rec", envelope_id_hex]`). Because each operation has a distinct path, **concurrent writes and forks NEVER overwrite each other** — Willow's 3D store preserves full multi-writer DAG history while still giving Meadowcap area authorization and WGPS 3D-RBSR sync!
     - **Mutable Heads, Presence, Residency Pruning & Erasure:** Placed at prefix-prunable paths:
       - Ephemeral presence/cursors: `["ephemeral", world_id, "seat", seat_id]` (newer timestamp automatically prunes stale cursor state without tombstones!).
       - Erasable / GDPR / residency-bounded subtrees (`#2091`, `IDEA-0020`): `["content", space_id, object_id, rev_id]` — writing a signed empty tombstone entry at prefix `["content", space_id, object_id]` with a strictly higher timestamp triggers Willow **prefix pruning**, deleting payload references cleanly across replicas while retaining audit metadata at `["audit", ...]` if policy requires it!
   - **Hash Profile Alignment:** Willow'25 uses `WILLIAM3` (Bab verifiable streaming hash) while ID uses `BLAKE3-256` (`iroh-blobs` Bao tree, `id-core/src/id_shape.rs`). Because Willow is a parameterized protocol (`willow_data-model.txt:36-46`), ID instantiates a dedicated **`id-willow/v1`** parameter profile using **`Ed25519` (`verify_strict`) + `BLAKE3-256` / Bao-tree verified streaming** (100% native to `iroh-blobs` and `id-core` — zero redundant double-hashing!), with an explicit translation boundary for external `Willow'25` (`WILLIAM3`) peers.
2. **Unifying `Meadowcap`, `id-core/src/graph/delegation.rs`, and `id-caps` (`Layer 2 <-> Layer 3`):**
   - `id-core/src/graph/delegation.rs`'s `Grant` (`space: SpaceAddress`, `grantor_key`, `grantee_key`, `scope: Scope(Vec<Vec<Term>>)`, `permissions: Permissions`, `not_before`, `expires`, `nonce`, `predecessor`) is **structurally isomorphic** to Meadowcap's `OwnedCapability` (`namespace_key`, `user_key`, `initial_authorisation`, `delegations: &[(Area, UserPublicKey, UserSignature)]`) — adding explicit `not_before`, `nonce`, typed path terms, and 5-bit `Permissions` (`Read | Append | Edit | Moderate | Delegate`)!
   - **Unified `IdCapChain v2`:** Encode Willow's 3D `Area` (`subspace: Any | Specific(pk)`, `path_prefix: TypedPath`, `time_range: [not_before, expires)`) directly inside `Grant.scope`, preserve Meadowcap's **communal vs. owned namespace bit** (`is_communal(namespace_pk) = (pk[0] & 1 == 0)` or explicit `SpaceKind::{Communal, Owned}` in `space_binding.rs`), and carry optional `query_ceiling` (allowed predicates, B18 disclosure profile, `max_steps`) and `world_scopes` (`id-caps`). Every `IdCapChain` can project losslessly down to a `MeadowcapAuthorisationToken` for WGPS wire sync!
3. **Bridging `CapTP` Live References to Persistent Signed Capabilities (`Layer 4 <-> Layer 2/3`):**
   - Per `B13-research-ocapn.md` and `federation.md:76-84`, OCapN/CapTP provides **live session references, promise pipelining, and certified handoffs**, NOT persistent signed graph history or general wire-level attenuation.
   - **Solution — Attenuating Facets + Signed-Cap Redemption:**
     - Inside a live CapTP session (`/id-captp/1`), an exported object (e.g., `GraphSpaceFacet`, `LiveQuerySubHandle`, `WorldSessionFacet`) is a Rust actor wrapping an immutable `IdCapChain` + `CapLedger` ceiling. Attenuating a live reference creates a new local wrapper actor holding a cryptographically attenuated child `IdCapChain` and exports its `desc:import-object` handle.
     - A **SturdyRef** (`ocapn://<endpoint-id>.iroh/s/<swiss-num>`) does NOT represent unbounded ambient authority: its `swiss-num` is a 32-byte commitment to a revocable, leased `IdCapChain` stored in the exporter's sturdyref table (or an encrypted/wrapped `IdCapChain` redeemed with PoP against the connecting peer's `session-pubkey`).
     - **Promise Pipelining Payoff:** Over a high-RTT link (e.g., 600 ms Tor Onion or relayed mobile link), a client can pipeline `redeem(sturdyref) -> open_space(space_id) -> subscribe_query(ir) -> fetch_first_page()` in **1 RTT instead of 4 RTTs** using CapTP `op:deliver` + `desc:answer` (`CapTP Specification.md:203-249`)!

### 3.3 Capability Lifecycle: Minting, Attenuation, Delegation, and Distributed Revocation

| Lifecycle Phase                                 | Communal Namespace (Personal Vault / P2P Chat)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Owned Namespace (Moderated Board / Hosted World / Hub)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Verification Invariant                                                                                                                                                                                                                                                                                                      |
| ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Minting**                                  | `is_communal(ns_pk) == true`. Zero-delegation root `CommunalCapability` is implicitly held by any `user_pk` over its own `subspace_id = user_pk` (`willow_meadowcap.txt:91`). **Zero central minter required.**                                                                                                                                                                                                                                                                                                                                                                                                        | `is_communal(ns_pk) == false`. Root `OwnedCapability` minted strictly by `namespace_sk` signing `(0x02\|0x03 \|\| user_pk \|\| initial_area \|\| permissions \|\| lease_window)` (`willow_meadowcap.txt:136-139`, `delegation.rs:783`). World root minted by `SpaceAddress` key (`space_binding.rs`).                                                                                                                                                                                                                                                                                                                                                                                                                 | Root signer MUST match `namespace_pk` (owned) or `subspace_pk` (communal). Verified strictly via `ed25519_dalek::VerifyingKey::verify_strict`.                                                                                                                                                                              |
| **2. Attenuation (Monotone Narrowing)**         | Holder signs child link narrowing any subset of 5 axes: (1) **3D Area** (`subspace`, `path` extension, narrower `[t_start, t_end]`), (2) **Permissions** (`Read/Append/Edit/Moderate/Delegate` + `WorldScopes`), (3) **Lease & Use Budget** (`expires' <= expires`, `uses' <= uses`), (4) **Query/Schema Ceiling** (allowed predicates, `WriterSet`, B18 disclosure, `max_steps`), (5) **Re-delegation** (`Delegate` bit optional, `depth <= max_depth = 16`).                                                                                                                                                         | Identical single pure verifier function `attenuate_check(parent, child)` (`design_attenuated_capabilities.md` Constraint C3), intersected dynamically at runtime with the world/host `CapLedger` ceiling (`effective = cap.funcs ∩ world.ceiling`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | **Monotonicity Proof:** Every link $i$ satisfies $\text{Area}_i \subseteq \text{Area}_{i-1}$, $\text{Perm}_i \subseteq \text{Perm}_{i-1}$, $[t^s_i, t^e_i] \subseteq [t^s_{i-1}, t^e_{i-1}]$, $\text{Delegate} \in \text{Perm}_{i-1}$. Any widening fails closed (`PermissionExceeded` / `ScopeExceeded` / `NotDelegable`). |
| **3. Delegation & Handoff**                     | Offline chained Ed25519 delegation (`IdCapChain` / `Meadowcap`) naming recipient's `grantee_key` (PoP-bound, never bare ambient bearer). For live cross-host introduction (`A` introduces `B` to `C`), use CapTP **Certified 3-Party Handoff** (`desc:handoff-give` signed by `A` + `desc:handoff-receive` signed by `B` with unique `handoff-count`, `CapTP Specification.md:890-1029`).                                                                                                                                                                                                                              | Same offline delegation chain (with `agent_delegation.rs` capping AI agents at `DELEGATION_DEPTH = 1` and `15m..=4h` lifetime by default) + CapTP 3-party handoff when handing live world/subscription facets across hosts.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Cycle detection (`DelegationCycle`), depth limit (`max_depth = 16`), replay nonce uniqueness (`ReplayConflict`, `delegation.rs:668-671`), and single-use `handoff-count`.                                                                                                                                                   |
| **4. Distributed Revocation (4-Layer Defense)** | **(1) Short-Lived Leases** (Jini pattern, Track A): default 15m–4h for agents/sessions, 1h–7d for peer sync caps; auto-expire without global coordination (`IDEA-0057`).<br>**(2) `p2panda-auth` + `p2panda-encryption` Key Rotation:** Signed removal op triggers `p2panda-auth`'s **strong-removal resolver** (invalidating concurrent manager actions & transitive descendants in causal DAG bubbles, `p2panda-auth_README.md:88-97`) + DCGKA $O(n)$ symmetric key rotation (`p2panda-encryption`) so revoked peers cannot decrypt future writes or live deltas (evolving to BeeKEM $O(\log n)$ under `IDEA-0054`). | Adds **(3) Willow Epoch / Subspace Overwrite & Policy-Epoch Bump:** Moderator/owner writes future-timestamped prefix-pruning tombstone over abusive subspace (`willow_meadowcap.txt:33`) and bumps `policy_epoch++`, immediately invalidating all `KeysetCursorV2` cursors, WGPS `ReadCapabilityHandle`s, and CapTP facets.<br>**(4) Signed Revocations, Staleness Bounds & Economic Clawback:** Replicated `sign_revocation` (`delegation.rs:585-596`) cascades via `revoke_tree`; delegated writes fail closed with `StaleFrontier` when `frontier_age > max_revocation_staleness_secs` (`delegation.rs:728-731`); scarce/economic grants integrate with `#2723` (`IDEA-0037`) hold/void/clawback & shortfall debt! | **CAP/FLP Honesty:** Disconnected peers cannot learn of remote revocations instantaneously, nor un-read already-decrypted plaintext (`research-authority.md:46,54`). Every UI and API surfaces exact `(policy_epoch, frontier_age, lease_exposure_window)` honestly.                                                        |

### 3.4 Per-Transport Capability Wire Encoding & Verification

Following `design_attenuated_capabilities.md` Constraint C1 and `federation.md:50`, **transport identity never grants authority**, and **a capability means the exact same thing across every wire** (`PROMPT.md` §Track E).

| Transport / Netlayer                                                       | Wire Framing & ALPN / Header                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Capability Encoding on the Wire                                                                                                                                                                                                                                                                                                                                                                           | Sender Proof-of-Possession (PoP) & Replay Defense                                                                                                                                                                                                                                                                                                    | Revocation & Lease Handling in Flight                                                                                                                                                                                                                                                                                                                  |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **1. iroh / QUIC (Native P2P & Hub-to-Hub)**                               | Unified ALPN **`/id-sync/1`** (`IDEA-0013`) with postcard `#5808` control negotiation, multiplexing WGPS LCMUX logical channels (`0=Reconciliation`, `1=Data`, `2=Overlap`, `3=Capability`, `4=PayloadRequest`, `willow_confidential-sync.txt:88-110`) + optional **`/id-captp/1`** bidirectional stream for CapTP Syrup/CBOR RPC.                                                                                                                                                                                                                                                                                              | **Sync:** `PioBindHash` (salted `PrivateInterest` hash — zero leakage of unshared namespaces!) -> `PioAnnounceOverlap` -> `PioBindReadCapability` carrying compact relative-encoded `IdCapChain` / `McCapability` + `AreaOfInterest` (`max_count`, `max_size`, `max_payload_power`).<br>**Live RPC:** CapTP `desc:import-object` / `desc:answer` backed by redeemed `IdCapChain`.                         | **Zero extra bearer token on the wire:** QUIC TLS 1.3 handshake authenticates the peer's Ed25519 `EndpointId`; `PioBindReadCapability` MUST verify `cap.receiver == peer_endpoint_id` (`willow_confidential-sync.txt:189`). CapTP binds per-session Ed25519 key in `op:start-session` + Crossed-Hellos tie-break (`CapTP Specification.md:533-554`). | Inline `CapRenew` frame on `CapabilityChannel` refreshes short leases seamlessly; `PolicyEpochBump` / `HandleRevoked` tears down affected `ReadCapabilityHandle`s & live query subscriptions immediately without dropping unaffected streams.                                                                                                          |
| **2. HTTP / REST & WebSocket (Agents, Hosted Edge, Web UI)**               | **REST:** HTTPS + `Id-Capability: v2.<base64url(canonical_cbor(IdCapChain))>` + **RFC 9421 HTTP Message Signatures** (`Signature-Input` & `Signature` covering `@method`, `@target-uri`, `content-digest`, `id-capability`, `created`, `nonce`) OR **RFC 9449 DPoP** (`DPoP: <JWT>` with Ed25519 `jwk`) OR ID's existing `x-id-nonce` + `x-id-proof` challenge (`id-sync/src/bridge_http.rs:18-26`).<br>**WebSocket (`/ws/query`, `/ws/stream`):** Initial upgrade authenticated via RFC 9421/DPoP (or browser session cookie bound to ephemeral WebCrypto Ed25519 key), followed by framed `SubAttach { cap_chain, pop_sig }`. | Full canonical-CBOR `IdCapChain` (base64url) on first call or cached via server-scoped `cap_ref` digest (`BLAKE3(IdCapChain)`) within the same TLS/WS session to cut header overhead. **Bearer-only query params forbidden** (prevents server log & `Referer` leakage); plain-web guest links use URL fragment `#cap=...` exchanged via `POST /v1/cap/session` for an `HttpOnly; SameSite=Strict` cookie. | RFC 9421 / DPoP / `x-id-proof` signs `(method, path, body_blake3, single_use_nonce)` with `grantee_sk`, defeating token theft & replay even if TLS terminates at a CDN/edge proxy (`bridge_http.rs:23`, RFC 9449 §4.3).                                                                                                                              | REST checks `(now, policy_epoch, revocation_set)` on every request; WS emits `SubRenewCap` in-band before lease expiry and pushes `PolicyEpochBump` / `-Retract` / `SubTerminated` immediately upon revocation.                                                                                                                                        |
| **3. Tor Onion / Noise / OCapN Netlayers**                                 | OCapN Peer Locator (`ocapn://<v3-onion-id>.onion` on port `9045` per `Netlayers.md:98-101`, or `ocapn://<pk>.noise` / `ocapn://<endpoint-id>.iroh`). Stream framing: Syrup (for external OCapN interop bridge) or length-prefixed canonical CBOR over Noise_XX / Tor v3 E2E circuit.                                                                                                                                                                                                                                                                                                                                            | **Bootstrap:** `op:start-session` (`captp-version = "1.0"`, `crypto-version = "Ed25519"`, signed `acceptable-location`).<br>**Redemption:** `fetch(swiss-num)` on bootstrap object `0` redeems an `ocapn-sturdyref` whose `swiss-num` names an attenuated `IdCapChain` (plus interactive PoP challenge against `grantee_key` if sender-constrained).                                                      | Per-session Ed25519 keypair signs `acceptable-location`, `desc:handoff-give`, and `desc:handoff-receive`; Tor v3 Onion Service provides network-layer anonymity & authenticated circuit encryption.                                                                                                                                                  | Promise pipelining amortizes Tor's 400–1,200 ms RTT `[Speculation]`; when a capability lease expires or is revoked, the exporter breaks outstanding promises (`break("cap_revoked")`) and refuses new `op:deliver` frames on that `export-pos`.                                                                                                        |
| **4. Offline / Asymmetric Bundles (`IDBUNDLE/1`, Willow Drop, Email/USB)** | `IDBUNDLE/1` (`id-core/src/idbundle.rs`, BLAKE3 manifest + entry digests) extended with an optional `willow-drop/v1` payload stream (`willowprotocol.org/specs/drop-format`, Bab/Bao verifiable payload slices), optionally HPKE-sealed via `p2panda-encryption` to recipient key or group epoch key.                                                                                                                                                                                                                                                                                                                           | Self-contained `CapBundle` entry inside the archive containing complete leaf-to-root `IdCapChain` + `MeadowcapAuthorisationToken` per `Entry` + signed `GraphRecord` envelopes + latest signed `RevocationFrontier` checkpoint known to sender.                                                                                                                                                           | Every embedded `GraphRecord` and `Entry` carries the writer's Ed25519 signature verified offline via `meadowcap_is_authorised_write` and `DelegationSet::authorize` — **zero reliance on delivery channel authenticity** (USB/email/relay can be untrusted!).                                                                                        | Receiver evaluates `DelegationSet::authorize` against its own `Clock { verifier_utc, frontier_age_secs }`: expired caps reject; stale-frontier delegated writes quarantine as `PendingFreshness` (`DelegationError::StaleFrontier`) until the peer syncs a fresh revocation frontier; stale reads succeed labeled `stale: true` (`delegation.rs:609`). |

---

## 4. Interoperability Capabilities for Non-ID Systems (Cross-Ref Track E)

External ecosystems MUST be able to read, write, and participate in ID graphs **without ambient authority, without installing the native ID stack, and with every external action auditable in the graph** (`PROMPT.md` §Track C, cross-referenced to Track E `IDEA-0454` & `#6280` MCP bridge).

### 4.1 REST-Only Agent Gateway Contract

- **Provisioning & Least Authority:** The owner binds an `AgentId` Ed25519 keypair via `RoleBinding` (`id-caps/src/agent_delegation.rs:112-153`, `DELEGATION_DEPTH = 1`, `lifetime_secs` in `900..=14_400` = 15m–4h) attenuated by an `IdCapChain` restricting `(space, typed_path_prefix, allowed_query_predicates, allowed_write_schemas, Read|Append)` plus a `PolicySession` sliding-window rate limit & quota budget (`id-caps/src/mcp_policy.rs:15-55`).
- **Wire Contract (Zero Native P2P Required):**
  - `POST /v1/graph/query` — submits `GraphQueryIR` (JSON canonical projection) or Falcor path-set, authenticated with RFC 9421 / RFC 9449 DPoP / `x-id-proof`; returns capability-filtered rows + `KeysetCursorV2`.
  - `GET /v1/graph/deltas?sub_id=...&cursor=...` (polling fallback for strict REST agents) OR `GET /v1/graph/subscribe` (`text/event-stream` SSE upgrade for lower latency, cross-ref Track E latency budgets).
  - `POST /v1/graph/records` — submits typed entity/link payload + `Idempotency-Key`; gateway validates schema & capability, wraps/co-signs or verifies agent's Ed25519 signature into a canonical `GraphRecord`, submits through `AppendAdmission`, and records a hash-chained `AuditEvent` (`agent_key, owner, space, cap_ref, outcome`, `agent_delegation.rs:9-11`) in the graph.
- **Confused-Deputy Prevention:** If an agent runs behind an OAuth/HTTP front door, the HTTP bearer token ONLY authenticates the transport hop; the signed `RoleBinding` + `IdCapChain` is ALWAYS the authority of record (`agent_delegation.rs:7-9`, `research-authority.md:31`).

### 4.2 Fediverse / ActivityPub Server Bridge Contract

- **W3C ActivityPub (`https://www.w3.org/TR/activitypub/`) + RFC 9421 HTTP Message Signatures:**
  - An **ActivityPub Bridge Actor** runs as an ordinary ID client holding **two strictly attenuated Bridge Capabilities** — NEVER a root/admin key:
    1. **Read Bridge Cap:** `Read`-only over `(space, path = /public/..., audience = Public | ExplicitlyFederated)` — structurally unable to read `Scoped` or private notes/graphs (`read_authority.rs:160-178`).
    2. **Write Bridge Cap:** `Append`-only strictly inside its own dedicated federated subspace `subspace = bridge_pk, path = /fediverse/<remote-domain>/<remote-actor>/...`, with `WriterSet` provenance tagged `OriginClass::ActivityPubBridge`.
  - **Inbound (`POST /ap/inbox`):** Bridge verifies the remote Mastodon/Pleroma/GoToSocial server's RFC 9421 HTTP Signature against the remote actor's fetched public key, maps ActivityPub `Create`/`Update`/`Delete`/`Like`/`Announce` JSON-LD objects into signed `GraphRecord` assertions carrying `(bridge_sig, remote_actor_uri, remote_activity_id, remote_http_sig_evidence)`. The bridge **never forges** a native ID user signature; local ID users decide via their `WriterSet` views (`IDEA-0005`/`0008`) which Fediverse domains/actors appear in their feeds!
  - **Outbound (`GraphSub -> Remote Follower Inboxes`):** Bridge subscribes to a live `GraphSub` over its `Read Bridge Cap` and pushes signed ActivityPub activities to registered follower inboxes via a durable outbox (`#10214`).
  - **Defederation & Revocation:** Blocking an abusive Fediverse instance is simply removing its path/domain from a `WriterSet` (user-level) or revoking/attenuating the bridge's subspace capability + Willow prefix-pruning cached remote payloads (host-level).

### 4.3 Plain Web Page / Browser Without ID Client Contract

- **Zero-Install Progressive Capability Flow:**
  - **Read / Interactive View (No WASM Required):** A user shares a link `https://host.example/view/<space>#cap=<base64url(GuestReadCap)>` (note `#` fragment so the capability is NEVER transmitted in HTTP `GET` paths, server logs, or `Referer` headers!). A tiny bootstrap script (or a direct `POST` form fallback for zero-JS clients with short-lived single-use redeem codes) generates an ephemeral WebCrypto Ed25519 keypair in the browser, binds it via `POST /v1/cap/redeem` -> receives an `HttpOnly; Secure; SameSite=Strict` session handle constrained strictly to `GuestReadCap` (read-only, attenuated 3D area, e.g. 24h lease). `id-web` renders native semantic HTML5 via `roc-html` / `id-render::lower` + live SSE `GraphSub` deltas!
  - **Guest Contribution (Comments / Forms / Playable Moves):** An attenuated **Submission Capability** (`Append`-only, schema-restricted to e.g. `id/type/comment/v1`, rate-limited, routed into `AppendAdmission` with `AppendMode::Moderated` or `Open`, `graph_admission.rs:88-94`) allows a plain web visitor to submit a form (`POST /v1/graph/submit`) without ambient cookies or site-wide permissions. Every submission is tagged `OriginClass::WebGateway(cap_digest)` in the graph so moderators and `WriterSet` views distinguish guest submissions from key-holding peers.
  - **Seamless Upgrade Path:** If the browser enables WASM (`roc-web-wasm`) + IndexedDB (`IDEA-0011`), it generates a persistent client keypair, requests a PoP-bound `IdCapChain`, and syncs its authorized offline working set (`IDEA-0369`) over WebSocket WGPS — same graph, zero app rewrite.

---

## 5. Heavy-Use Scale + Local-First P2P Invariant (`PROMPT.md` §0)

Every piece of this architecture satisfies **both** hosting extremes with **zero protocol bifurcation and zero app rewrites** (extending `IDEA-0021`, `IDEA-0212`, `IDEA-0455`):

### 5.1 Shape A — Local-First P2P (Laptop + Friend via `iroh` Ticket, Zero Central Infrastructure)

1. **Alice's Laptop (`id serve --local`):** Runs single-binary `id` backed by embedded `redb` (`GraphIndex` + `p2panda` log + `DelegationSet`). Alice creates a communal or owned space `S` using her local Ed25519 keypair (`0` servers contacted).
2. **Minting an Invite Ticket:** Alice mints an attenuated `IdCapChain` / `Meadowcap` capability for Bob (e.g., `Read | Append` on `/notes/trip/*`, 7-day renewable lease, or a single-use `SturdyRef` invite) and packs `(iroh::EndpointAddr, SpaceAddress, CapTicket)` into an `id://` invite ticket / QR code (`id-core/src/qr.rs`).
3. **Direct Sync & Live Queries:** Bob's `id` dials Alice's `EndpointId` directly over `iroh 1.x` QUIC (mDNS on LAN, direct UDP holepunching on WAN, or end-to-end encrypted packet relay — zero central authority in the trust path!). On `/id-sync/1`, Alice and Bob run WGPS **PIO** (revealing only shared namespaces) + **3D-RBSR / `LogSync`** (crossing over at 3.5% diff per `sync_method.rs:36`), then open a live `/id-captp/1` stream for pipelined live-query delta subscriptions (`GraphSub`).
4. **Offline Operation:** When Bob goes offline on a train, his local `redb` `GraphIndex` evaluates `GraphQueryIR` (Falcor + Datalog) over his authorized working set (`IDEA-0369`), queues signed local `GraphRecord` drafts in his subspace, and reconciles cleanly via 3D-RBSR upon reconnect — with stale delegated reads labeled honestly (`delegation.rs:609`).

### 5.2 Shape B — Heavy-Use Scale (100s–1,000s Concurrent Users, Multi-TB Graphs, High Bandwidth)

```text
  [100s–1,000s Clients: iroh QUIC / WS / REST / CapTP / ActivityPub Bridges]
                         │
                         ▼
  ┌─────────────────────────────────────────────────────────────────────────┐
  │  Stateless Edge / Query Router & Live-Sub Fan-Out Tier                  │
  │  • Verifies IdCapChain / Meadowcap / RFC 9421 / DPoP at edge            │
  │  • Groups subscribers by VisKey = H(query || writer_set || cap || epoch)│
  │  • Runs Tier-1 Predicate Router + Tier-2 Visibility-Partitioned DBSP    │
  │  • Routes 3D Area reads/writes directly to owning Shard(ns, subspace)   │
  └──────────────────────┬──────────────────────────┬───────────────────────┘
                         │                          │
      Delta Stream       ▼                          ▼   Point/Range Queries
  ┌─────────────────────────────┐      ┌────────────────────────────────────┐
  │  Change-Feed Spine (Track B)│      │  3D-Sharded Storage & Index Tier   │
  │  • Redpanda / NATS JetStream│◄─────┤  • Partitioned by Willow 3D coords │
  │    (IDEA-0154, IDEA-0443)   │      │    (NamespaceId, Subspace/Prefix)  │
  │  • Partitioned by SpaceId   │      │  • Hot: redb / Turso / Postgres    │
  │  • Carries signed envelopes │      │    read replicas (Spill v2 #7573)  │
  │    + policy_epoch bumps     │      │  • Cold TB History: Parquet / S3   │
  └─────────────────────────────┘      │    (IDEA-0444) + iroh-blobs R2/S3  │
                                       └────────────────────────────────────┘
```

- **Why Willow 3D Coordinates Make Multi-TB Sharding Natural:** Because Meadowcap capabilities and `GraphQueryIR` queries scope explicitly by `(NamespaceId, SubspaceId, PathPrefix)`, a multi-TB hub shards `GraphIndex` + `graph_willow_3d` along those exact boundaries — avoiding global scatter-gather joins and matching ID's jurisdiction-partitioned hosting model (`#5528`, `#3898`, `#9935`)!
- **Why Shared Visibility-Partitioned IVM Eliminates Fan-Out Cliffs:** When 1,000 users watch the same public board, tournament world, or curated feed, all 1,000 share **one** `VisKey` DBSP circuit and receive multicast serialized delta frames (`O(1)` incremental query evaluation + bounded credit-paced fan-out), rather than executing 1,000 redundant joins per commit.
- **Measured Baseline & Honest Scale Ceilings (`scale.md`):** On `main`, the reference Ryzen 7 7840U measured 11,001 worlds in 197.90 MiB RSS (`scale.md:23-30`), but hub defaults still cap at 256 open worlds (`#15056`) and 1,024 sessions (`#16266`, closed; remaining hub cap tracked on `#15056` / `#13088`), and `query.rs` is still an unindexed in-memory scan. Moving `query.rs` onto `GraphIndex` + keyset cursors + shared IVM directly unlocks the 10×/100× feasibility targets (`#13088`, `#6281`).

### 5.3 Mandatory Measurement & Benchmark Plan (`#5685`, `#13088`)

Per `PROMPT.md` (_"benchmarks or it didn't happen"_), every performance claim above requires concrete, reproducible benchmark suites before being promoted to shipped guarantees (numeric targets below are design hypotheses marked `[Speculation]`):

| Benchmark / Oracle Fixture                                                        | Workload Parameters                                                                                                                                                                                       | Metrics Recorded                                                                                                                                          | Pass / Non-Regression Oracle                                                                                                                                                            |
| --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. `bench_graph_index_keyset_vs_offset`**                                       | Synthetic corpus of $10^5$, $10^6$, $10^7$ signed triples in `redb` (and $10^8$ on server tier), 1–4 pattern joins, page 1 vs page 1,000 (`limit = 100`).                                                 | p50/p95/p99 latency, `scanned_rows`, RSS delta, bytes read.                                                                                               | Keyset `KeysetCursorV2` page-1,000 latency within 2× of page-1 (proving $O(\log N)$ vs $O(N)$ offset blowup); target p95 `< 10 ms` at $10^7$ triples on NVMe `[Speculation]`.           |
| **2. `bench_live_sub_fanout`**                                                    | 100 / 1,000 / 5,000 concurrent subscribers (80% shared public `VisKey`, 20% unique private `VisKey`) under 500–2,000 graph commits/sec (`#8239` group-commit baseline).                                   | Commit-to-delta p99 latency, CPU %, RSS per subscriber, slow-consumer `SubGapReset` memory bound.                                                         | Shared `VisKey` CPU grows sub-linearly with subscriber count; slow consumer caps memory at configured ring size (`<= 256 KiB/sub`); target p99 `< 50 ms` at 1,000 subs `[Speculation]`. |
| **3. `oracle_paired_world_noninterference`** (`#13583`, `IDEA-0227`, `IDEA-0240`) | Two stores $\mathcal{D}_1, \mathcal{D}_2$ identical on visible subgraph $\text{Vis}(C)$, differing by 0 vs 10,000 hidden triples/nodes (including hidden shortcut `A -> H -> B` and 20 private FTS docs). | Byte-by-byte comparison of rows, order, `COUNT`, `Cost.scanned`, `KeysetCursorV2`, errors, and live deltas across Falcor, Datalog, SQL/PGQ, and WGPS PIO. | **Zero byte difference** under `LowDisclosure` across all 4 query/sync surfaces; revoking a grant mid-pagination fails closed with zero new rows emitted.                               |
| **4. `bench_wgps_pio_3drbsr_vs_logsync`**                                         | Two peers with $10^5$–$10^6$ entries across 100 subspaces, varying divergence from 0.1% to 20%, plus 50 unshared private namespaces.                                                                      | Round trips, control bytes, payload bytes, CPU time, and leaked unshared namespace count (must be `0`).                                                   | Validates 3.5% `LogSync` vs 3D-RBSR crossover (`sync_method.rs:36`) and proves 0 unshared namespace disclosure during PIO handshake.                                                    |
| **5. `bench_captp_pipelining_wan_tor`**                                           | Simulated 200 ms WAN and 800 ms Tor RTT link executing a 4-step `redeem -> open_space -> subscribe -> first_page` sequence.                                                                               | Wall-clock time-to-first-frame, total RTT count, crossed-hellos resolution convergence, GC export count after close.                                      | Pipelined CapTP achieves `1 RTT` (~200–800 ms) vs `4 RTT` (~800–3,200 ms) `[Speculation]`, with `0` leaked export handles after `op:gc-exports`.                                        |

---

## Ideas for the inventory

### Updates to Existing Phase 0 Entries (`IDEA-0001..0457`)

Do **not** duplicate these existing Phase 0 entries in Phase 2 — update their `sources`, `statement`, or cross-links to incorporate Track C's verified code audit and concrete architecture:

| Existing ID                                 | Current Title (Phase 0)                                                        | Track C Refinement / Update for Phase 2                                                                                                                                                                                                                   |
| ------------------------------------------- | ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`IDEA-0003`**                             | SQL/PGQ graph query as a capability boundary                                   | Cross-link unified `GraphQueryIR v1` (§2.1) and paired-world non-interference invariant NI-1 (§2.2); confirm `#5909` bounded `MATCH` lowering without making SQL a mandatory core parser.                                                                 |
| **`IDEA-0005` / `IDEA-0008`**               | Accept-all ingest with writer-set views / Writer sets v2                       | Link to Track C §1.3 external-creation workflow (`AppendAdmission` + `WriterSet` visibility) and §1.4 `graph_author_seq` index + `VisKey` shared-IVM partitioning.                                                                                        |
| **`IDEA-0006`**                             | Reconstruction is admission                                                    | Confirm external creations, REST/ActivityPub/Web bridges (§4), and offline Willow Drop/`IDBUNDLE` imports (§3.4) all pass through signed-envelope reconstruction & admission.                                                                             |
| **`IDEA-0013`**                             | One `/id-sync/1` handshake with range-store seam                               | Extend `/id-sync/1` handshake to multiplex WGPS Confidential Sync (PIO + 3D-RBSR) alongside `LogSync` using the 3.5% crossover (`sync_method.rs:36`) over `iroh 1.x` (§3.2, §3.4).                                                                        |
| **`IDEA-0015` / `IDEA-0445`**               | Falcor-style path-set navigation / Rust Falcor evaluation                      | **Resolve `IDEA-0445`:** verified on `crates.io` and GitHub (`2026-12-02`) that no production general-purpose Rust Falcor crate exists; recommend building a compact Rust path-set lowerer directly over `NavGraph` + `GraphQueryIR` (linked to `#7612`). |
| **`IDEA-0023`**                             | Long-term path to decentralised capabilities (OCapN/keyhive direction)         | Deepen with Track C's concrete 5-layer interop architecture unifying `p2panda` (already in `pkgs/id`), `Willow/Meadowcap/WGPS`, and `Spritely/CapTP/OCapN` (§3.2–3.4), including 4-layer distributed revocation.                                          |
| **`IDEA-0037` / `IDEA-0095`**               | Grant lifecycle: pending holds, clawback & shortfall debt                      | Cross-link into Track C's 4-layer distributed revocation stack (§3.3) as the economic finality / clawback tier for scarce grants (`#2723`, `#2294`, `#2295`).                                                                                             |
| **`IDEA-0054`**                             | Group encryption and authorization, long term                                  | Note verified `p2panda-encryption` (`DataScheme` DCGKA) is already vendored in `id-groups/src/encryption/scheme.rs` and upstream `p2panda-spaces@0.8.2` landed (`2026-11-25`), still requiring external crypto audit before high-risk E2EE claims.        |
| **`IDEA-0056` / `IDEA-0057`**               | Attenuated capabilities / Bounded offline delegation exposure                  | Ground in unified `IdCapChain v2` (5-axis monotone narrowing combining Meadowcap 3D areas + `delegation.rs` + `id-caps`) and Jini-style short leases (`15m..=4h` agents, `1h..=7d` sync caps).                                                            |
| **`IDEA-0063`**                             | Capability-style friend and document authorization (keyhive/p2panda)           | Update status note: `p2panda-auth` is now in `pkgs/id/Cargo.toml:180`; combine `p2panda-auth` DAG strong-removal with Meadowcap 3D area capabilities (§3.2).                                                                                              |
| **`IDEA-0064` / `IDEA-0313`**               | CapTP bridge spike / OCapN comparative interop experiment                      | Update verified crate status: `glowcap@0.1.9` (`2026-11-27`, Zig+C-ABI, unaudited); adopt OCapN-inspired semantics natively in Rust over `/id-captp/1` first, keeping Syrup wire interop as an opt-in bridge (§3.1–3.2).                                  |
| **`IDEA-0112` / `IDEA-0206`**               | Replication metadata entitlement / Partial replication with existence privacy  | Directly addressed by WGPS **Private Interest Overlap (PIO)** (`PioBindHash` / `PioAnnounceOverlap` / `PioBindReadCapability`) over `/id-sync/1` (§3.2, §3.4).                                                                                            |
| **`IDEA-0148` / `IDEA-0243`**               | Schema migration as read projection / Versioned schema registry                | Link to Track C §1.4 open typed schema registry replacing `navigation.rs`'s closed 8-variant `NodeKind`/`EdgeKind` enums while preserving `version.rs`'s equal-schema `succeeds` rule.                                                                    |
| **`IDEA-0188`**                             | A real event and blob access policy for shared knowledge                       | Addressed by unifying Meadowcap `ReadCapability` (WGPS replication gate), `ReadAuthority`, and `id-groups` DCGKA encryption under `IdCapChain v2` (§3.2–3.3).                                                                                             |
| **`IDEA-0222` / `IDEA-0227` / `IDEA-0240`** | Atlas derived visibility / Low-disclosure projection / Ranking statistics leak | Synthesized into Formal Non-Interference Invariant NI-1 + 6 closed side-channel vectors (incl. `query.rs:442` error oracle, `Cost.scanned` budget oracle, and fail-closed intermediate hops, §2.2); link `#13583`.                                        |
| **`IDEA-0226`**                             | Delta and binary frames for graph updates                                      | Extended into full `GraphSub v1` live-query delta protocol (`+Insert`/`-Retract`/`~Update`/credits/watermarks, §1.2).                                                                                                                                     |
| **`IDEA-0229`**                             | Evaluate query-language options (`#10236`)                                     | Feed Track C §2.1 comparative matrix (Falcor + Bounded Stratified Datalog + SQL/PGQ over one `GraphQueryIR`) directly into `#10236` without imposing a single default string parser.                                                                      |
| **`IDEA-0238`**                             | Navigation cursor bound to authority                                           | Verified concrete gap on `main`: `id-core/src/graph/navigation.rs:439-480` omits `policy_epoch` and `snapshot_frontier`, and `cursor.rs:44` uses $O(N)$ `after: u64` offset — both unified into `KeysetCursorV2` (§1.4).                                  |

### New Candidate Inventory Entries (TOML)

```toml
# Track C candidate inventory entries (provisional IDs IDEA-TC-01..IDEA-TC-12)
# Schema matches pkgs/id/book/research/idea-inventory.toml (Phase 0, PR #18442).

[[idea]]
id = "IDEA-TC-01"
title = "Wire GraphQueryIR evaluator directly onto GraphIndex with keyset pagination"
statement = "Replace id-core/src/graph/query.rs's O(|visible|^k) in-memory Snapshot nested-loop scan and O(N) offset cursor (cursor.rs) with an indexed join evaluator backed by GraphIndex (SPO/POS/OSP) and authority-bound KeysetCursorV2 (binding query_digest, snapshot_anchor, policy_epoch, cap_scope_hash, and last sort/assertion key)."
area = "graph-and-query"
kind = "proposal"
size = "L"
tier = 1
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "pkgs/id/crates/id-core/src/graph/query.rs:450", "pkgs/id/crates/id-core/src/graph/cursor.rs:44", "pkgs/id/crates/id-store/src/graph_index.rs:588"]
depends_on = "IDEA-0003; IDEA-0238; GraphIndex redb tables"
unblocks = "TB-scale graph pagination; live query subscriptions; IDEA-0015; IDEA-0223; IDEA-0224"

[[idea]]
id = "IDEA-TC-02"
title = "Live graph query subscriptions (GraphSub v1) with causal watermarks and credit backpressure"
statement = "Add reactive graph query subscriptions that stream an initial snapshot with a causal watermark followed by incremental +Insert/-Retract/~Update deltas with attributed provenance, anti-equivocation sequence+digest resume cursors, credit-based flow control, and explicit GapReset/PolicyEpochBump signaling."
area = "graph-and-query"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "pkgs/id/crates/id-store/src/stream_subscribe.rs:82"]
depends_on = "IDEA-TC-01; IDEA-0226; IDEA-TC-04"
unblocks = "Real-time reactive graph apps; zero-polling D5 web/TUI graph; ActivityPub outbound bridge; hub fan-out"

[[idea]]
id = "IDEA-TC-03"
title = "Visibility-partitioned shared IVM fan-out (predicate router + DBSP)"
statement = "Scale live graph subscriptions to 100s-1,000s concurrent users via a two-tier engine: an O(1) predicate-indexed delta router for simple patterns plus DBSP/Differential-Dataflow incremental views shared strictly across subscribers with identical VisKey = H(query_digest, writer_set, cap_scope, policy_epoch)."
area = "graph-and-query"
kind = "proposal"
size = "XL"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "https://arxiv.org/abs/2203.16684"]
depends_on = "IDEA-TC-02; IDEA-0005; IDEA-0008"
unblocks = "1,000-user public world/board query fan-out; IDEA-0035 scale targets; #13088 100x feasibility"

[[idea]]
id = "IDEA-TC-04"
title = "Secondary covering indexes and incremental retraction table for GraphIndex"
statement = "Extend id-store/src/graph_index.rs beyond append-only SPO/POS/OSP with graph_type_time, graph_author_seq, graph_willow_3d, and graph_retractions tables so deletions, supersessions, writer-set scans, and Willow 3D area queries execute incrementally without full GraphIndex::rebuild()."
area = "store-and-data"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "pkgs/id/crates/id-store/src/graph_index.rs:442"]
depends_on = "IDEA-0007; IDEA-0014"
unblocks = "IDEA-TC-01; IDEA-TC-02; IDEA-TC-08; TB-scale feeds and writer-set projections"

[[idea]]
id = "IDEA-TC-05"
title = "External typed object, entity, and link creation pipeline with AppendAdmission and watcher fan-out"
statement = "Expose one capability-scoped write API for CLI tools, external apps, and agents to submit signed GraphRecord entities and links validated against the versioned schema registry and routed through AppendAdmission (idempotent, epoch-fenced) and WriterSet projections, triggering live GraphSub notifications."
area = "graph-and-query"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "pkgs/id/crates/id-events/src/graph_admission.rs:63", "pkgs/id/crates/id-core/src/graph/record.rs:360"]
depends_on = "IDEA-0006; IDEA-0007; IDEA-0243; IDEA-TC-02"
unblocks = "Cross-app graph composition (#13880); external CLI/agent graph authoring; IDEA-TC-10; IDEA-TC-11"

[[idea]]
id = "IDEA-TC-06"
title = "Bounded stratified Datalog surface compiled into GraphQueryIR"
statement = "Add a bounded, stratified Datalog rule and recursive-reachability surface (capped by max_strata, max_hops, max_derived_tuples, max_steps) compiled onto GraphQueryIR for transitive closure (succeeds*, contains*, delegation/dependency DAGs) evaluated strictly over capability-filtered base relations."
area = "graph-and-query"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "https://github.com/developing-today/code/issues/10236"]
depends_on = "IDEA-TC-01; IDEA-0229; IDEA-TC-07"
unblocks = "Recursive graph queries; declarative moderation/trust views; multi-hop DAG navigation"
issues = [10236]

[[idea]]
id = "IDEA-TC-07"
title = "Paired-world non-interference suite closing query existence, step-budget, cursor, and hidden-hop side channels"
statement = "Enforce and verify NI-1 non-interference across Falcor, Datalog, SQL/PGQ, and WGPS PIO: push capability/writer-set filters to scan leaves before joins/aggregates/ORDER BY/LIMIT, hide UnauthorizedGraph under LowDisclosure, separate DoS fuel from caller-visible Cost.scanned, and default hidden intermediate hops to fail-closed invisibility with opt-in opaque stubs."
area = "capabilities"
kind = "proposal"
size = "L"
tier = 1
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "pkgs/id/crates/id-core/src/graph/query.rs:436", "https://github.com/developing-today/code/issues/13583"]
depends_on = "IDEA-0003; IDEA-0227; IDEA-0240; IDEA-TC-01"
unblocks = "Zero-leak remote/federated queries; #13583 acceptance; safe multi-tenant hubs"
issues = [13583]

[[idea]]
id = "IDEA-TC-08"
title = "IdCapChain v2 and id-willow/v1 profile unifying p2panda logs, Willow 3D areas, Meadowcap, and delegation.rs"
statement = "Define the id-willow/v1 parameter instantiation (Ed25519 verify_strict + BLAKE3/Bao over iroh 1.x) and IdCapChain v2 unifying Meadowcap communal/owned 3D Area capabilities with id-core/src/graph/delegation.rs typed scopes, id-caps ceilings, and dual append-only vs prefix-prunable Willow path conventions."
area = "capabilities"
kind = "proposal"
size = "XL"
tier = 1
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "https://willowprotocol.org/specs/meadowcap/index.html", "https://willowprotocol.org/specs/willow25/index.html", "pkgs/id/crates/id-core/src/graph/delegation.rs:277"]
depends_on = "IDEA-0013; IDEA-0023; IDEA-0056; IDEA-TC-04"
unblocks = "WGPS confidential sync over /id-sync/1; unified offline-verifiable P2P capabilities; prefix-pruning erasure (#2091)"

[[idea]]
id = "IDEA-TC-09"
title = "WGPS Confidential Sync (PIO + 3D-RBSR) and CapTP pipelining (/id-captp/1) over iroh 1.x"
statement = "Implement Willow Confidential Sync Private Interest Overlap (PioBindHash/PioAnnounceOverlap/PioBindReadCapability) and 3D Range-Based Set Reconciliation over /id-sync/1 (integrated with the 3.5% LogSync crossover), plus an /id-captp/1 session stream providing promise pipelining, signed-cap SturdyRef redemption, and certified 3-party handoffs."
area = "sync-and-transport"
kind = "proposal"
size = "XL"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "https://willowprotocol.org/specs/confidential-sync/index.html", "https://github.com/ocapn/ocapn/blob/main/draft-specifications/CapTP%20Specification.md"]
depends_on = "IDEA-0013; IDEA-0112; IDEA-0206; IDEA-TC-08"
unblocks = "Zero-metadata-leak P2P sync; 1-RTT Tor/WAN world & query pipelining; 3-party cross-host introductions; Willow Drop/IDBUNDLE interop"

[[idea]]
id = "IDEA-TC-10"
title = "Four-layer distributed capability revocation (Jini leases, p2panda-auth/DCGKA rotation, Willow epoch/prefix overwrite, signed revocations & clawback)"
statement = "Standardize distributed revocation across four composable tiers: short-lived renewable leases bounding offline exposure, p2panda-auth strong-removal + DCGKA symmetric key rotation for forward confidentiality, Willow policy-epoch bumps + future-timestamped prefix overwrites in owned namespaces, and replicated signed revocations with StaleFrontier write fencing and #2723 clawback."
area = "authority-and-trust"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "pkgs/id/crates/id-core/src/graph/delegation.rs:718", "pkgs/id/crates/id-groups/src/encryption/scheme.rs"]
depends_on = "IDEA-TC-08; IDEA-0037; IDEA-0054; IDEA-0057"
unblocks = "Honest offline revocation UX; safe delegated sync & agent sessions; multi-node group removal"

[[idea]]
id = "IDEA-TC-11"
title = "Sender-constrained HTTP/REST/WS capability wire profile (RFC 9421 / RFC 9449 DPoP) and REST-only agent gateway"
statement = "Bind IdCapChain v2 capabilities over HTTP/REST and WebSocket via RFC 9421 HTTP Message Signatures or RFC 9449 DPoP (unifying with bridge_http.rs x-id-proof), exposing /v1/graph/{query,deltas,subscribe,records} for REST-only agents under depth-1 RoleBindings, PolicySession budgets, and hash-chained graph audit records."
area = "sync-and-transport"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "https://www.rfc-editor.org/rfc/rfc9449.txt", "https://www.rfc-editor.org/rfc/rfc9421.txt", "pkgs/id/crates/id-sync/src/bridge_http.rs:18"]
depends_on = "IDEA-TC-05; IDEA-TC-08; IDEA-0454"
unblocks = "Non-ID REST agents reading/writing ID graphs safely; browser DPoP sessions; MCP HTTP transport (#6280)"

[[idea]]
id = "IDEA-TC-12"
title = "Attenuated ActivityPub/Fediverse bridge and zero-install fragment-to-DPoP plain web capability gateway"
statement = "Define non-ambient bridge capability contracts for (a) an ActivityPub bridge actor holding Read-public + Append-subspace capabilities with RFC 9421 remote verification and WriterSet defederation, and (b) a plain-browser capability gateway exchanging URL-fragment #cap tokens for HttpOnly/WebCrypto-DPoP sessions rendering semantic HTML5 + SSE deltas and moderated guest form submissions."
area = "sync-and-transport"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md", "https://www.w3.org/TR/activitypub/", "pkgs/id/crates/id-store/src/read_authority.rs:151"]
depends_on = "IDEA-TC-02; IDEA-TC-05; IDEA-TC-11; IDEA-0005"
unblocks = "Fediverse bidirectional participation without ambient authority; zero-install browser guests in ID graphs and worlds"
```

---

## Candidate issues

### Existing Open Issues to Comment / Link (No Twin Issue)

Verified live `OPEN` in `developing-today/code` (`2026-12-02`) — comment a link to this research record and the refined acceptance criteria rather than filing duplicate issues:

| Open Issue                  | Current Title                                                                                                                         | Specific Track C Link / Comment Payload                                                                                                                                                                                                                  |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`#7612`**                 | `id: implement native graph navigation API v1 (per #5831 decision record)`                                                            | Link `IDEA-0015` / `IDEA-0445` / `IDEA-TC-01`: confirm no mature Rust Falcor crate exists; note `navigation.rs:439-480` `NavCursor` currently omits `policy_epoch` and `snapshot_frontier` (`IDEA-0238`) and hardcodes 8 `NodeKind`/`EdgeKind` variants. |
| **`#10236`**                | `Evaluate query-language options without selecting one by default`                                                                    | Link §2.1 comparative matrix (Falcor path-sets + Bounded Stratified Datalog + SQL/PGQ over canonical `GraphQueryIR`) and `IDEA-TC-06` as direct input to `query-language-options.{md,json}`.                                                             |
| **`#13583`**                | `id/atlas: define and verify visibility of derived graph and search results per reader profile`                                       | Link §2.2 Formal Non-Interference Invariant NI-1, `IDEA-TC-07`, and the 6 side-channel closures (including `query.rs:442` `UnauthorizedGraph` oracle, `Cost.scanned` budget oracle, and fail-closed hidden intermediate hops).                           |
| **`#10235`** & **`#14037`** | `Bounded graph viewer over query pages` / `app(id-apps): the core graph app`                                                          | Link `IDEA-TC-01` (keyset pagination over `GraphIndex`), `IDEA-TC-02` (`GraphSub v1` live deltas replacing `default_home/graph.rs` polling), and `IDEA-TC-05` (external typed link creation).                                                            |
| **`#10192`** & **`#10194`** | `Implement ordered lifecycle hooks and fixed acceptance gate` / `Model peer, link, storage, tier, and namespace planes independently` | Link `IDEA-TC-04` (incremental retraction + secondary index lifecycle hooks) and §3.2 5-layer separation confirming `p2panda`/`Willow`/`CapTP` map cleanly onto independent planes.                                                                      |
| **`#10267`**                | `Wire versioned public module exports and verify Rust/TypeScript conformance`                                                         | Link §1.1 audit of `id-core/src/graph/*`, `id-store/src/graph_index.rs`, and `id-sync/src/federation/slices/b17..b18` wiring into one public query/capability API.                                                                                       |
| **`#2091`**                 | `id: delete requests, server delete policies, federated delete replication`                                                           | Link §3.2 Willow prefix-pruning path convention (`["content", space, obj, rev]` vs immutable `["ops", ...]`) and `IDEA-TC-08`/`IDEA-TC-10`.                                                                                                              |
| **`#2723`**                 | `id: implement grant lifecycle per #2254 spec — registry, pending holds, attestations, clawback/debt, revocation policy`              | Link `IDEA-TC-10` showing how `#2723` forms Tier 4 (economic clawback/shortfall) of ID's 4-layer distributed revocation stack.                                                                                                                           |
| **`#5674`**                 | `id: design: Wire format & transport adapters — postcard schema, non-UDP carriers, relays/proxies`                                    | Link §3.4 per-transport capability wire encoding table (`iroh /id-sync/1`, RFC 9421/DPoP HTTP/WS, Tor/Noise/OCapN netlayers, `IDBUNDLE`/Willow Drop).                                                                                                    |
| **`#6280`**                 | `id(phase-14): Agents in worlds (MCP bridge)`                                                                                         | Link §4.1 REST-only agent gateway contract (`IDEA-TC-11`) ensuring transport tokens never replace signed `RoleBinding` + `IdCapChain` + `PolicySession` budgets.                                                                                         |
| **`#5685`** & **`#13088`**  | `DoS suite & performance benchmark programme` / `100x feasibility run`                                                                | Link §5.3 5-fixture benchmark & non-interference measurement plan (keyset scaling, 1,000-sub shared IVM fan-out, WGPS PIO vs LogSync, CapTP pipelining).                                                                                                 |
| **`#18437`**                | `ID research fan-out`                                                                                                                 | Reference with `Refs #18437` upon landing Track C doc & Phase 2 inventory aggregation (never auto-closing `#18437`).                                                                                                                                     |

### New GitHub Issues to File

Each candidate issue below is verified to have **no open duplicate** among the 109 open `app/id` issues (`2026-12-02`) and carries concrete acceptance criteria:

1. **`feat(graph): wire GraphQueryIR onto GraphIndex with authority-bound KeysetCursorV2 and retraction table`**
   - **Labels:** `app/id`, `kind/feature`, `priority/high`, `effort/l`
   - **Inventory Links:** `IDEA-TC-01`, `IDEA-TC-04`, `IDEA-0238` | **Refs:** `#18437`, `#7612`, `#10235`
   - **Dependencies:** `id-store/src/graph_index.rs`, `id-core/src/graph/{query,cursor,navigation}.rs`
   - **Acceptance Criteria:** (1) `GraphIndex` adds incremental `graph_retractions`, `graph_type_time`, and `graph_author_seq` tables without requiring full `rebuild()` on deletion/supersession; (2) `query::run` executes conjunctive multi-pattern joins over `GraphIndex` instead of O($N^k$) in-memory `Snapshot` scanning; (3) unified `KeysetCursorV2` replaces both `cursor.rs`'s `after: u64` offset and `navigation.rs`'s policy-blind `NavCursor`, invalidating immediately on `policy_epoch` or `cap_scope_hash` change; (4) `bench_graph_index_keyset_vs_offset` proves $O(\log N)$ page-1,000 stability at $10^6$ triples.
2. **`feat(graph): implement GraphSub v1 live query subscriptions with causal watermarks, credit backpressure, and visibility-partitioned IVM`**
   - **Labels:** `app/id`, `kind/feature`, `priority/high`, `effort/xl`
   - **Inventory Links:** `IDEA-TC-02`, `IDEA-TC-03`, `IDEA-0226` | **Refs:** `#18437`, `#13088`, `#14037`
   - **Dependencies:** Issue #1 above (`IDEA-TC-01`, `IDEA-TC-04`), `id-store/src/stream_subscribe.rs`
   - **Acceptance Criteria:** (1) Subscription state machine delivers `SubSnapshotPage` -> `SubDeltaBatch (+Insert/-Retract/~Update)` with attributed support tracking (retracting 1 of 2 supports emits `~Update`, not `-Retract`); (2) sequence+digest resume cursors detect equivocation (`CursorMismatch`) and slow-consumer overflow emits `SubGapReset` with bounded per-sub ring memory; (3) Tier-1 predicate router + Tier-2 DBSP/IVM shares views ONLY across identical `VisKey` hashes; (4) `bench_live_sub_fanout` measures 100 and 1,000 subscribers under 1,000 commits/sec with zero cross-scope leakage.
3. **`feat(graph): external typed object/entity/link creation pipeline with open versioned schema registry and AppendAdmission`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`, `effort/m`
   - **Inventory Links:** `IDEA-TC-05`, `IDEA-0243`, `IDEA-0148` | **Refs:** `#18437`, `#13880`, `#10192`
   - **Dependencies:** `id-core/src/graph/{record,version}.rs`, `id-events/src/graph_admission.rs`, `IDEA-0005`
   - **Acceptance Criteria:** (1) Open versioned schema registry replaces closed 8-variant `NodeKind`/`EdgeKind` assumptions while retaining equal-schema `id/succeeds` and Cambria read-projection support; (2) external CLI/app/agent write API validates signatures, write capabilities, schema constraints, and idempotency keys via `AppendAdmission` before committing and emitting `GraphSub` deltas; (3) fixture proves an external tool creates a typed link observed live by an independent watching app under `WriterSet` filtering without touching app internals.
4. **`feat(graph): add bounded stratified Datalog rule surface over GraphQueryIR`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`, `effort/l`
   - **Inventory Links:** `IDEA-TC-06`, `IDEA-0229` | **Refs:** `#18437`, `#10236`
   - **Dependencies:** Issue #1 (`IDEA-TC-01`), `#10236` decision record
   - **Acceptance Criteria:** (1) Stratified semi-naive evaluator supports bounded transitive closure (`succeeds*`, `contains*`, group/delegation DAGs) strictly capped by `(max_strata, max_iterations, max_derived_tuples, max_steps)`; (2) unstratified negation or unbounded recursion fails closed with structured error; (3) hidden intermediate hops `A -> H -> B` NEVER derive `reachable(A, B)` under default fail-closed invisibility (verified by `oracle_paired_world_noninterference`).
5. **`security(graph): enforce NI-1 paired-world non-interference across query errors, Cost.scanned budgets, and redacted hop stubs`**
   - **Labels:** `app/id`, `kind/security`, `priority/high`, `effort/l`
   - **Inventory Links:** `IDEA-TC-07`, `IDEA-0227`, `IDEA-0240` | **Refs:** `#18437`, `#13583`
   - **Dependencies:** Issue #1 (`IDEA-TC-01`), `b18_query_privacy.rs`
   - **Acceptance Criteria:** (1) `query.rs:442` `UnauthorizedGraph` gated by B18 disclosure profile (`LowDisclosure` returns uniform empty/`NotFound`); (2) caller-visible `Cost.scanned` counts only authorized rows while internal DoS fuel bounds total work independently; (3) automated `oracle_paired_world_noninterference` CI fixture passes with zero byte differences across Falcor, Datalog, SQL/PGQ, and cursor pagination between paired worlds differing by 10,000 hidden records.
6. **`feat(caps): unify IdCapChain v2 and id-willow/v1 profile (Meadowcap 3D areas + delegation.rs + 4-layer distributed revocation)`**
   - **Labels:** `app/id`, `kind/feature`, `priority/high`, `effort/xl`
   - **Inventory Links:** `IDEA-TC-08`, `IDEA-TC-10`, `IDEA-0023`, `IDEA-0056`, `IDEA-0057` | **Refs:** `#18437`, `#2723`, `#2091`
   - **Dependencies:** `id-core/src/graph/delegation.rs`, `id-groups/src/encryption/scheme.rs`, `id-caps`
   - **Acceptance Criteria:** (1) Canonical `IdCapChain v2` encodes communal vs. owned namespaces, 3D Willow `Area` + typed path prefixes, 5-axis monotone attenuation verified by one pure Rust function, and lossless projection to Meadowcap tokens; (2) 4-layer revocation tested end-to-end (lease expiry, `p2panda-auth` strong-removal + DCGKA key rotation, Willow policy-epoch/prefix-overwrite, signed revocation + `StaleFrontier` write fencing); (3) zero dependency on legacy `iroh 0.34` `iroh-willow`.
7. **`feat(sync): implement WGPS Confidential Sync (PIO + 3D-RBSR) on /id-sync/1 and CapTP promise-pipelining stream (/id-captp/1)`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`, `effort/xl`
   - **Inventory Links:** `IDEA-TC-09`, `IDEA-0013`, `IDEA-0112`, `IDEA-0206`, `IDEA-0064`, `IDEA-0313` | **Refs:** `#18437`, `#5674`
   - **Dependencies:** Issue #6 (`IDEA-TC-08`), `id-sync/src/log_sync.rs`, `id-core/src/sync_method.rs`
   - **Acceptance Criteria:** (1) `/id-sync/1` negotiates WGPS PIO (`PioBindHash`/`PioAnnounceOverlap`/`PioBindReadCapability`) disclosing zero unshared namespaces, then runs 3D-RBSR or `LogSync` using the 3.5% crossover over `iroh 1.x`; (2) `/id-captp/1` implements `op:start-session` (Crossed-Hellos tie-break), `op:deliver` + `desc:answer` promise pipelining, signed-cap `SturdyRef` redemption, `desc:handoff-give`/`receive`, and `op:gc-exports`/`gc-answers`; (3) Willow Drop <-> `IDBUNDLE/1` round-trip fixture and `bench_captp_pipelining_wan_tor` pass.
8. **`feat(web,sync): sender-constrained REST/WS capability gateway (RFC 9421/DPoP), ActivityPub bridge, and plain-web fragment-to-DPoP gateway`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`, `effort/l`
   - **Inventory Links:** `IDEA-TC-11`, `IDEA-TC-12`, `IDEA-0454` | **Refs:** `#18437`, `#6280`
   - **Dependencies:** Issue #2 (`IDEA-TC-02`), Issue #3 (`IDEA-TC-05`), Issue #6 (`IDEA-TC-08`)
   - **Acceptance Criteria:** (1) `/v1/graph/{query,deltas,subscribe,records}` verifies RFC 9421 or RFC 9449 DPoP-bound `IdCapChain v2` with zero ambient authority and emits graph `AuditEvent`s; (2) ActivityPub bridge actor holds strictly `Read-public` + `Append-subspace` caps, verifies inbound RFC 9421 signatures, never forges native ID signatures, and supports `WriterSet` defederation; (3) plain browser `#cap=...` fragment exchanges via `POST /v1/cap/redeem` to `HttpOnly` + WebCrypto-DPoP session rendering semantic HTML5 + SSE deltas and moderated form submissions with zero WASM required.

---

## References & Verified Primary Sources

- **Developing-Today `code` (`main` @ `0625e277cef41951ba1d3726fc46472178cf781f`):**
  - `doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`
  - `pkgs/id/book/research/{idea-inventory.toml,graph.md,research-graph.md,research-authority.md,federation.md,research-provenance.md,research-discovery-search.md,store.md,scale.md}`
  - `doc/2026-10-09T09-59-07Z_design_attenuated_capabilities/2026-10-09T09-59-07Z_design_attenuated_capabilities.md`
  - `doc/2026-10-10T06-00-00Z_research_identity_capabilities/2026-10-10T06-00-00Z_research_identity_capabilities.md`
  - `doc/2026-11-08T06-45-00Z_design_id_query_local_remote_v1/2026-11-08T06-45-00Z_design_id_query_local_remote_v1.md`
  - `doc/2026-11-08_decision_id5909_sql_pgq_capability.md`
  - `doc/2026-11-13T03-40-00Z_design_id-atlas-summit/part-b/B13-research-ocapn.md`
  - `pkgs/id/Cargo.toml` (`L161-190`), `pkgs/id/crates/id-core/src/graph/{record.rs,term.rs,query.rs,cursor.rs,version.rs,delegation.rs,space_binding.rs,navigation.rs}`, `pkgs/id/crates/id-core/src/{petname.rs,idbundle.rs,sync_method.rs}`, `pkgs/id/crates/id-store/src/{graph_index.rs,stream_subscribe.rs,read_authority.rs,chain.rs}`, `pkgs/id/crates/id-events/src/graph_admission.rs`, `pkgs/id/crates/id-caps/src/{agent_delegation.rs,mcp_policy.rs}`, `pkgs/id/crates/id-groups/src/encryption/scheme.rs`, `pkgs/id/crates/id-sync/src/{protocol.rs,log_sync.rs,bridge_http.rs,federation/slices/b17_query_grants.rs,federation/slices/b18_query_privacy.rs}`, `pkgs/id/crates/id-web/src/default_home/graph.rs`.
- **p2panda:** `https://github.com/p2panda/p2panda` (`v0.8.2`: `p2panda-core`, `p2panda-auth`, `p2panda-encryption`, `p2panda-spaces`, `p2panda-sync`, `p2panda-net`); M. Weidner, M. Kleppmann, D. Hugenroth, A. R. Beresford (2020), _"Key Agreement for Decentralized Secure Group Messaging with Strong Security Guarantees"_ (DCGKA), IACR ePrint 2020/1281 (`https://eprint.iacr.org/2020/1281.pdf`, cited in `p2panda-encryption/README.md`).
- **Willow Protocol, Meadowcap & Earthstar Lineage:** `https://willowprotocol.org/specs/data-model/index.html` (Final), `https://willowprotocol.org/specs/meadowcap/index.html` (Final 2025-11-21), `https://willowprotocol.org/specs/willow25/index.html` (Proposal), `https://willowprotocol.org/specs/confidential-sync/index.html` (Proposal), `https://willowprotocol.org/specs/drop-format/index.html`; Rust workspace `https://codeberg.org/worm-blossom/willow_rs` (`willow-data-model@0.8.0`, `meadowcap@0.6.0`, `willow25@0.7.12`); `https://github.com/n0-computer/iroh-willow`; `https://github.com/earthstar-project`.
- **Spritely / OCapN / CapTP / Petnames:** `https://github.com/ocapn/ocapn` (`draft-specifications/CapTP Specification.md`, `Locators.md`, `Netlayers.md`, `Model.md`); `https://github.com/glowcap-org/glowcap` (`v0.1.9`); M. Stiegler (2005/2010), _"Introduction to Petname Systems"_ (cited in `research_identity_capabilities.md`); N. Hardy (1988), _"The Confused Deputy"_ (cited in `research-authority.md`); M. S. Miller (2006), _"Robust Composition: Towards a Unified Approach to Access Control and Concurrency Control"_ (cited in `research-authority.md`).
- **Query Engines, IVM & Interop Standards:** M. Budiu, T. Chajed, F. McSherry, L. Ryzhyk, V. Tannen (VLDB 2023), _"DBSP: Automatic Incremental View Maintenance for Rich Query Languages"_ (`https://arxiv.org/abs/2203.16684`, `dbsp@0.394.0` / `https://github.com/feldera/feldera`); F. McSherry et al. (CIDR 2013), _"Differential Dataflow"_ (`differential-dataflow@0.26.1` / `https://github.com/TimelyDataflow/differential-dataflow`); `ascent@0.8.1` (`https://github.com/s-arash/ascent`); `cozo@0.7.6`; `https://github.com/Netflix/falcor` (`https://netflix.github.io/falcor/documentation/jsongraph.html`); ISO/IEC 9075-16:2023, _Information technology — Database languages SQL — Part 16: Property Graph Queries (SQL/PGQ)_ `[Bibliographic reference; full text not fetched on VM]`; IETF RFC 9449 (_OAuth 2.0 Demonstrating Proof of Possession (DPoP)_, Sept 2023, `https://www.rfc-editor.org/rfc/rfc9449.txt`); IETF RFC 9421 (_HTTP Message Signatures_, Feb 2024, `https://www.rfc-editor.org/rfc/rfc9421.txt`); W3C Recommendation _ActivityPub_ (`https://www.w3.org/TR/activitypub/`); Ink & Switch _Cambria_ (`https://www.inkandswitch.com/project/cambria/`, cited in `research-provenance.md`); J. M. Hellerstein & P. Alvaro (2019), _"Keeping CALM: When Distributed Consistency is Easy"_ (`https://arxiv.org/abs/1901.01930`, cited in `research-provenance.md`).

## 2026-12-09T22-40-00Z Implementation: keyset cursor first slice (#21519)

The first slice of #21519 lands the cursor half of `IDEA-0566` on the
existing in-memory evaluator. `graph::query::run` now issues cursor
format v3 (`Cursor::keyset`), which binds the query digest, the visible
snapshot frontier (the snapshot anchor), the authority generation (the
policy epoch), a BLAKE3 hash of the readable graph set (the cap scope
hash), and the identity `(graph, record tag, record digest, index)` of
every assertion the page's last row matched. A resumed page seeks just
past that row, skipping earlier candidates by binary search without
counting a step, so on a hot node every page costs its page size plus
one look-ahead row, not the rows already returned.

Deviations from §1.4: the cursor carries assertion identities, not term
bytes, since the identity alone fixes a row's place in the stable order;
and it is not AEAD-sealed. It names only assertions the caller can
already read, and a forged identity can only move where a page starts
inside the caller's own visible rows, so sealing is deferred to the
GraphIndex-backed evaluator, where the anchor may not be scope-derived.
Offset (v2) cursors are refused once they pass the query, frontier and
generation checks, so stale v2 tokens still report expiry as before.
Still open under #21519: the GraphIndex-backed join evaluator, the
secondary covering indexes and the retraction table.

## 2026-12-09T23-10-00Z Implementation: bounded reachability first slice (#21524)

The first slice of `IDEA-0570` adds `graph::reach`, the linear recursive
rule `reach(Y) :- edge(start, Y). reach(Y) :- reach(X), edge(X, Y).`
over one edge predicate, forward or backward, optionally inside one
named graph. It reads the same capability-filtered base relation as
`graph::query`, so hidden graphs change neither the result, its frontier
nor its cost, and named hidden graphs follow the disclosure profile.
Evaluation is semi-naive breadth-first, bounded by `max_hops` (part of
the answer: `closed` says whether the closure was exhausted within it),
`max_derived` and `max_steps` (both refuse rather than return a partial
closure). General stratified rules, negation and compilation onto a
GraphQueryIR remain open under #21524.

## 2026-12-10T09-30-00Z Implementation: live query subscriptions first slice (#21460)

The first slice of `IDEA-0505` (GraphSub v1) adds `graph::subscription`.
A `Subscription` holds one conjunctive query open across snapshots: it
sends the full result once as a `SubSnapshot` with a causal watermark
(the policy-scoped visible frontier plus the policy epoch), then only
support-counted deltas, so a row with two supporting matches losing one
is an `Update`, never a `Retract`. Every event is sequenced and carries a
BLAKE3 digest chained over the previous one; `LiveView` rejects forged,
reordered or equivocating streams, and a `ResumeCursor` (seq + digest)
replays retained batches after a reconnect. Delivery is credit-metered.
The undelivered queue and the retained history are both bounded: a slow
consumer, a resume from before the history, or a policy-epoch bump gets a
`GapReset` with a fresh snapshot instead of unbounded buffering. Results
come from `query::run` under the caller's read policy, so a subscription
never sees more than a one-shot query. This slice re-evaluates and diffs
on each update; shared incremental views and transport remain open.

## 2026-12-10T14-30-00Z Implementation: query feeds for GraphSub (#21460)

`graph::live_sub` (#21693) already held the shared GraphSub v1 core: views
per visibility key, chained delta batches, credits, resume and gap resets.
It took raw `Change`s and knew nothing about queries, and
`graph::subscription` (the slice above) duplicated it with its own
per-subscriber stream. The new `graph::live_query` connects the two halves
instead of adding a third. A `QueryFeed` holds one conjunctive query under
a caller scope. It evaluates the query with `query::run` under the read
policy, diffs the result against the last one, and commits per-match
`Assert`/`Withdraw` changes to the `LiveSubHost` view keyed by
BLAKE3(scope ‖ query digest). Row keys are the projected terms as
length-prefixed canonical CBOR, so the value stays empty. A single-pattern
match is supported by its record digest and index, and a join match by one
hashed support over every matched pair. When `authority_generation`
changes, the feed commits first and then bumps the view's policy epoch, so
every subscriber is gap-reset before it can read the batch that crossed
the policy change. The same change fixes `Subscription::resume`, which
accepted the chain base as a resume point after the oldest retained batch
had been pruned and so skipped it. New consumers should build on
`live_sub` + `live_query`. Retiring `graph::subscription`, incremental
evaluation and the store commit hook remain open.
