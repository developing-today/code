# Research-Inventory Triage — Graph & Query Part 3: Zero-Leakage Search, AI Reader, & Accelerators

- **Snapshot commit**: `842e72beb09933678e9dfb5527f51ae56abf1851`
- **Generated (UTC)**: `2026-12-09T23:42:56Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 9 un-issued `graph-and-query` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0221`, `IDEA-0228`, `IDEA-0235`, `IDEA-0237`, `IDEA-0240`, `IDEA-0442`, `IDEA-0445`, `IDEA-0557`, `IDEA-0646`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21500`, `#21541`, `#13583`, `#5842`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (2026-12-27, verified at `aa87628744`)**: Three graph/query code slices have landed in `pkgs/id/crates/id-core/src/graph/` since the `2026-12-09` snapshot (`842e72beb0`):
>
> - **`IDEA-0557` / `#21500` (`GraphAcceleratorPort`)**: First code slice landed in `pkgs/id/crates/id-core/src/graph/accelerator.rs` (376 lines), providing `VisibilityScope`, `MaskedMatrix`, `Degree`, `AccelError`, `GraphAcceleratorPort`, and `ReferenceAccelerator` with pre-algorithm edge masking and staleness binding (`AccelError::StaleMask`); SuiteSparse:GraphBLAS + `LAGraph` FFI (`IDEA-0442`) remains future work.
> - **Packet `G3-C` (`IDEA-0445`, Falcor path-set navigation)**: Native path-set graph reads borrowing Falcor's request shape (not the library) landed in `pkgs/id/crates/id-core/src/graph/path_set.rs` (516 lines, `IDEA-0498`, `Refs #23395`), exposing `GraphPath`, `PathSetRequest`, `PathSetResponse`, `PathOutcome`, `PathSource`, `resolve`, and `merge`.
> - **Related GraphQL guard**: Pre-execution static AST caps, introspection refusal, and capability-filtered field pruning landed in `pkgs/id/crates/id-core/src/graph/graphql_guard.rs` (312 lines, `#21451`, `IDEA-0467` / `IDEA-0593`: `GqlDocument`, `GraphqlCaps`, `FieldPolicy`, `GuardReport`, `GuardError`, `guard`).
> - **Still open**: Packets `G3-A` (`IDEA-0228`, `IDEA-0240`, `IDEA-0646`), `G3-B` (`IDEA-0221`), and `G3-D` (`IDEA-0235`) remain unlanded in `pkgs/id/crates/` at `aa87628744`.

## 1. Entry Accounting Table (9 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                       |
| ----------- | ---- | ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0221` | 3    | **Clustered -> Packet G3-B** | AI over notes (`#5842`) treating the model strictly as a reader inside the asker's computed read set.                                         |
| `IDEA-0228` | 3    | **Clustered -> Packet G3-A** | Embedding model generation migration at a pinned frontier with atomic generation-pointer switch.                                              |
| `IDEA-0235` | 3    | **Clustered -> Packet G3-D** | Graph-hygiene remediation toolkit (`PR-09`: prune 17 stale closed `blockedBy`, reparent 18 open issues on closed parents, add missing edges). |
| `IDEA-0237` | 3    | **Deduped -> open `#21541`** | Kitty graphics extensions (unicode placeholders, animation frames, sixel, additional codecs) are tracked under `#21541`.                      |
| `IDEA-0240` | 3    | **Clustered -> Packet G3-A** | Ranking statistics must not leak private rows (authorized-local BM25, partitioned scopes, or versioned public weighting).                     |
| `IDEA-0442` | 3    | **Deduped -> open `#21500`** | GraphBLAS/SuiteSparse optional analytics accelerator evaluation is covered by `#21500`.                                                       |
| `IDEA-0445` | 3    | **Clustered -> Packet G3-C** | Evaluate existing Rust Falcor implementation against ID's path-set navigation design before building bespoke.                                 |
| `IDEA-0557` | 3    | **Deduped -> open `#21500`** | Capability-masked `GraphAcceleratorPort` for SuiteSparse:GraphBLAS and Differential Dataflow is verbatim `#21500`.                            |
| `IDEA-0646` | 2    | **Clustered -> Packet G3-A** | Capability-partitioned Tantivy, FTS5, and vector graph search with zero authority/BM25/ANN leakage (`#13583`).                                |

## 2. Issue-Ready Packets

### Packet G3-A: Zero-leakage capability-partitioned Tantivy/FTS5/vector search and atomic embedding migrations

- **Proposed title**: `security(id-search): implement capability-partitioned Tantivy/FTS5/vector search with zero BM25/ANN leakage (#13583) and atomic embedding migrations`
- **Covers**: `IDEA-0646`, `IDEA-0240`, `IDEA-0228`
- **Problem statement**: Shared BM25 IDF and global ANN indexes leak information about private rows (`#13583`, `IDEA-0227`), and embedding upgrades lack pinned-frontier dual-build atomic pointer switches.
- **Acceptance criteria**:
  1. Partition Tantivy/FTS5/vector indexes by authorization scope so private rows cannot alter visible rankings or recall.
  2. Support dual-generation embedding builds at a pinned frontier with atomic pointer cutover.

### Packet G3-B: Read-set-confined AI over notes (`#5842`)

- **Proposed title**: `feat(id-ai): enforce strict asker read-set confinement for AI over notes retrieval, ranking, and citations (#5842)`
- **Covers**: `IDEA-0221`
- **Problem statement**: AI-assisted querying over notes must operate with zero ambient authority, restricting retrieval, ranking, generation, and citations strictly to the asker's computed read set.
- **Acceptance criteria**:
  1. Enforce read-set filtering prior to retrieval/ranking and verify zero citation or content leakage across negative-authority fixtures.

### Packet G3-C: Rust Falcor path-set navigation evaluation

- **Proposed title**: `spike(id-query): evaluate existing Rust Falcor implementation against ID path-set navigation requirements`
- **Covers**: `IDEA-0445`
- **Problem statement**: Before building a bespoke path-set navigation layer, evaluate the existing Rust Falcor-style implementation for fit, authority binding, and maintenance overhead.
- **Acceptance criteria**:
  1. Publish a short adopt-vs-build evaluation note with benchmark and capability-compatibility findings.

### Packet G3-D: Issue-graph hygiene remediation toolkit (`PR-09`)

- **Proposed title**: `chore(triage): run PR-09 graph-hygiene remediation (prune 17 stale blockedBy edges, reparent 18 open issues)`
- **Covers**: `IDEA-0235`
- **Problem statement**: Live census records 17 stale closed `blockedBy` edges, 18 open issues parented to closed issues, and missing prose-to-native dependency edges.
- **Acceptance criteria**:
  1. Execute and verify the graph-hygiene remediation script against the live issue dependency graph.

## 3. Fleet Schedule Registry Cross-Reference

Cloudflare Worker cron triggers and scheduled CI workflows for `developing-today/code` are tracked in [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 7 — Cloudflare Worker cron triggers, L1015–L1049, `19` rows listed under `17 entries` heading; Surface 4 — GitHub Actions schedules, L801–L922). At snapshot `54139e24d12e` (`2027-01-02T18:55:34Z`), Surface 4 registered `107/107` top-level `on.schedule` workflows across `202` workflow files in `.github/workflows/` (including `.github/workflows/tofu-cloudflare.yml`). No search, accelerator, or Worker cron files were modified by this doc-only cross-reference.
