# Research-Inventory Triage — Graph & Query Part 1: Query Engine, Datalog, & Authority-Bound Navigation

- **Snapshot commit**: `842e72beb09933678e9dfb5527f51ae56abf1851`
- **Generated (UTC)**: `2026-12-09T23:42:56Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `graph-and-query` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0225`, `IDEA-0226`, `IDEA-0227`, `IDEA-0230`, `IDEA-0233`, `IDEA-0238`, `IDEA-0239`, `IDEA-0566`, `IDEA-0567`, `IDEA-0570`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21460`, `#805`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (2026-12-30, `main` at `bb5a4ab491`):** Core query-engine, live-subscription (`GraphSub` v1), and native graph-navigation slices triaged at `842e72beb099` now have landed implementations in `pkgs/id/crates/id-core/`:
>
> - **`IDEA-0566` (Packet G1-A, `#21519`):** Keyset-resumable graph query cursors bound to query, frontier, authority generation, capability scope, and last-row assertion identities are implemented in `pkgs/id/crates/id-core/src/graph/query.rs` (1,852 lines) and `pkgs/id/crates/id-core/src/graph/cursor.rs` (491 lines; tested by `pkgs/id/crates/id-core/tests/graph_query_keyset_cursor_resume.rs`).
> - **`IDEA-0570` (Packet G1-B, `#21524`):** Bounded stratified Datalog evaluation over graph snapshots (`Program`, `Rule`, `Literal`, `DatalogLimits`, `DerivedTuple`, `Evaluation`, `evaluate`, building on `pkgs/id/crates/id-core/src/graph/reach.rs`) is implemented in `pkgs/id/crates/id-core/src/graph/datalog.rs` (1,276 lines; tested by `pkgs/id/crates/id-core/tests/graph_datalog_stratified.rs`).
> - **`IDEA-0567` (`#21460`, `GraphSub` v1 live subscriptions — partially landed):** Pure subscription state machine (`LiveSubHost`, `VisKey`, `Support`, `DeltaOp`, `CausalWatermark` in `pkgs/id/crates/id-core/src/graph/live_sub.rs`, 1,589 lines), wire frames and host/client session mirror (`MAX_FRAME_BYTES`, `SubRegister`, `CapVerifier`, `CursorTracker` in `pkgs/id/crates/id-core/src/graph/live_sub_wire.rs`, 1,329 lines), conjunctive query feeds (`QueryFeed`, `row_key`, `decode_row_key` in `pkgs/id/crates/id-core/src/graph/live_query.rs`, 2,360 lines), and live-query quota accounting (`LiveQuota`, `LiveUsage`, `LiveQuotaError`, `LiveCharge` in `pkgs/id/crates/id-core/src/graph/live_query_quota.rs`, 418 lines) have landed; carrier wiring and capability-cohort DBSP fan-out remain open.
> - **Packets G1-C & G1-D (`IDEA-0233`, `IDEA-0238`, `#7612` / `#5831` — partially landed):** Store-agnostic typed graph navigation (`NavGraph`, `NodeKind`, `EdgeKind`, `neighbors`, `backlinks`, `threads_for_object`, `history_for_object`, `path`, `Request` in `pkgs/id/crates/id-core/src/graph/navigation.rs`, 2,023 lines) and its shared wire executor (`WireGraph`, `WireRequest`, `WireResponse`, `execute`, `execute_json` in `pkgs/id/crates/id-core/src/graph/navigation_wire.rs`, 1,172 lines) have landed; federated remote fan-out (`IDEA-0239`), disclosure-identical low-visibility projections (`IDEA-0227`), structured end-to-end result explanations (`IDEA-0230`), and Packet G1-E (`IDEA-0225`, `IDEA-0226` / `#805`) remain open.

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                                     |
| ----------- | ---- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0225` | 3    | **Clustered -> Packet G1-E** | Cross-server resolution for board graph edges (backlinks and jump-through across all three edge kinds).                                                     |
| `IDEA-0226` | 3    | **Clustered -> Packet G1-E** | Delta and binary frames for graph updates (`F12.11`, `#805`) replacing whole-object transfers.                                                              |
| `IDEA-0227` | 3    | **Clustered -> Packet G1-D** | Disclosure-identical low-visibility projection (identical observable output whether unreadable subgraph is empty or full).                                  |
| `IDEA-0230` | 3    | **Clustered -> Packet G1-D** | Structured end-to-end graph result explanation (source profile, CID, causal cut, acting lens/curator, derived-index version).                               |
| `IDEA-0233` | 3    | **Clustered -> Packet G1-C** | Front-door query parity across scripting/API, agent, and CLI plus server-side filtered federated fan-out.                                                   |
| `IDEA-0238` | 3    | **Clustered -> Packet G1-D** | Navigation cursor bound to operation, normalized args, visible snapshot, policy epoch, and last sort key (invalidated on authority change).                 |
| `IDEA-0239` | 3    | **Clustered -> Packet G1-C** | Querying local and remote ID servers (v1) with sensitivity classification, bounded owner override, and read-only-by-default pagination.                     |
| `IDEA-0566` | 1    | **Clustered -> Packet G1-A** | Wire `GraphQueryIR` evaluator directly onto `GraphIndex` with keyset pagination (eliminating `O(\|visible\|^k)` nested-loop scan and `O(N)` offset cursor). |
| `IDEA-0567` | 2    | **Deduped -> open `#21460`** | Capability-cohort coalesced live graph fan-out (predicate router, DBSP shared IVM, adaptive tick batching) is verbatim `#21460`.                            |
| `IDEA-0570` | 3    | **Clustered -> Packet G1-B** | Bounded stratified Datalog surface compiled into `GraphQueryIR` (`max_strata`, `max_hops`, `max_derived_tuples`, `max_steps`).                              |

## 2. Issue-Ready Packets

### Packet G1-A: Indexed `GraphQueryIR` evaluator over `GraphIndex` with keyset pagination

- **Proposed title**: `perf(id-core): wire GraphQueryIR join evaluator directly onto GraphIndex with keyset pagination`
- **Covers**: `IDEA-0566`
- **Problem statement**: `id-core/src/graph/query.rs` performs `O(|visible|^k)` in-memory nested-loop scans and `cursor.rs` uses `O(N)` offset cursors, bottlenecking large graph queries.
- **Acceptance criteria**:
  1. Replace nested-loop scans with indexed `GraphIndex` joins and keyset pagination preserving identical authorized result sets.

### Packet G1-B: Bounded stratified Datalog surface compiled into `GraphQueryIR`

- **Proposed title**: `feat(id-core): add bounded stratified Datalog rule and recursive-reachability surface over GraphQueryIR`
- **Covers**: `IDEA-0570`
- **Problem statement**: Transitive reachability and derived graph rules lack a bounded declarative query surface.
- **Acceptance criteria**:
  1. Compile stratified Datalog rules into `GraphQueryIR` enforcing explicit `max_strata`, `max_hops`, `max_derived_tuples`, and `max_steps` caps.

### Packet G1-C: Unified local/remote v1 query model, front-door parity, and federated fan-out

- **Proposed title**: `feat(id-query): prove scripting/agent/CLI front-door query parity and add sensitivity-classified federated remote fan-out`
- **Covers**: `IDEA-0233`, `IDEA-0239`
- **Problem statement**: Scripting/API, agent, and CLI front doors need proven (not asserted) query parity across local and remote servers with sensitivity classification, bounded owner override, and server-side filtered fan-out.
- **Acceptance criteria**:
  1. Add cross-front-door parity tests and implement filtered federated query fan-out with bounded owner override.

### Packet G1-D: Authority-bound cursors, disclosure-identical projections, and end-to-end result explanations

- **Proposed title**: `security(id-query): bind navigation cursors to policy epoch, enforce disclosure-identical projections, and add result explanations`
- **Covers**: `IDEA-0238`, `IDEA-0227`, `IDEA-0230`
- **Problem statement**: Cursors must invalidate on policy-epoch changes, low-disclosure callers must see identical projections regardless of unreadable subgraph population, and callers need structured provenance explanations.
- **Acceptance criteria**:
  1. Bind cursors to `(op, args, snapshot, policy_epoch, sort_key)`, test empty-vs-full unreadable equivalence, and emit structured explain records.

### Packet G1-E: Delta/binary graph update frames (`#805`) and cross-server board edge resolution

- **Proposed title**: `feat(id-sync,id-boards): ship delta/binary graph update frames (F12.11, #805) and cross-server board edge resolution`
- **Covers**: `IDEA-0226`, `IDEA-0225`
- **Problem statement**: Node-to-node graph updates still transfer whole objects instead of delta/binary frames (`#805`), and board backlinks/jump-through only resolve locally.
- **Acceptance criteria**:
  1. Implement delta/binary graph update framing and cross-server resolution for all three board edge kinds.

## Fleet Schedule Registry & CI Cross-Reference

Recurring documentation, drift, and verification cadences governing this repository are tracked in [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (re-audited at `352f2fd8cd85`: `Surface 9` OpenClaw gateway fleet trials L1028–L1044 and `Surface 4` GitHub Actions schedules L765–L886, 104/105 top-level `on.schedule` workflows registered across 199 `.github/workflows/*.yml` files; `.github/workflows/tofu-cloudflare.yml` unregistered in Surface 4).

Relevant scheduled workflows:

- [`drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`)
- [`id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`, cron `41 8 * * *`, `workflow_dispatch`)
- [`id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, `workflow_call`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`)
- [`code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`)
