# Research-Inventory Triage — Store & Data Part 4: Graph Indexes, Names, & Visibility

- **Snapshot commit**: `aadb96b5c734c840c4e6e09b444dee21c3342af9`
- **Generated (UTC)**: `2026-12-09T20:52:02Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `store-and-data` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0029`, `IDEA-0156`, `IDEA-0158`, `IDEA-0161`, `IDEA-0166`, `IDEA-0167`, `IDEA-0177`, `IDEA-0179`, `IDEA-0568`, `IDEA-0637`).
- **Dedupe evidence**: Checked live GitHub issues (closed `#13880`, closed `#14037`, open `#21519`, `#21508`, `#5683`, `#14790`) and `pkgs/id/crates/id-core/src/boundary.rs:7`, `pkgs/id/crates/id-store/src/grant_authority.rs:27`, `pkgs/id/crates/id-store/src/graph_index.rs:442`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                                         | Target Packet / Existing Issue / Reason                                                                                                                                                                         |
| ----------- | ---- | --------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0029` | 2    | **Superseded / closed (`#13880`, `#14037` closed)** | Both the unifying epic `#13880` and core graph app `#14037` are now closed.                                                                                                                                     |
| `IDEA-0156` | 3    | **Clustered -> Packet S4-D**                        | Backlinks as head-based projections (not stored data) and note forks as first-class graph objects with provenance.                                                                                              |
| `IDEA-0158` | 3    | **Clustered -> Packet S4-B**                        | Boundary design later steps (`#5683`): storage, subject evidence evaluation, and enforcement (`boundary.rs:7`).                                                                                                 |
| `IDEA-0161` | 3    | **Clustered -> Packet S4-B**                        | Derived-visibility profiles per reader class (strict readers observe identical IDs/counts/cursors/rank when stores differ only by protected facts).                                                             |
| `IDEA-0166` | 3    | **Clustered -> Packet S4-D**                        | Friendly names v2 with cross-store fan-out (`#2259` lineage).                                                                                                                                                   |
| `IDEA-0167` | 3    | **Clustered -> Packet S4-D**                        | Friendly-name references resolved against a local per-store index with ranked candidates and explicit ambiguity rendering states.                                                                               |
| `IDEA-0177` | 3    | **Clustered -> Packet S4-B**                        | Persist grants in the store layer (`grant_authority.rs:27` currently only reads; later slice of `#14790`).                                                                                                      |
| `IDEA-0179` | 3    | **Clustered -> Packet S4-C**                        | Private inbox profile (mailbox authority bound to recipient/purpose/expiry/limits, deposit vs list/read separation, expiry clearing).                                                                           |
| `IDEA-0568` | 1    | **Deduped -> open `#21519`**                        | `GraphIndex` retraction table and query integration are tracked in `#21519` (note: secondary covering tables `graph_type_time`, `graph_author_seq`, `graph_willow_3d` should be verified/included in `#21519`). |
| `IDEA-0637` | 3    | **Clustered -> Packet S4-A**                        | Throttled background expand-contract migration runner for multi-TB hubs (resumable watermark checkpoints, bounded `QuotaCap` IOPS, original v1 bytes preserved, instant rollback).                              |

## 2. Issue-Ready Packets

### Packet S4-A: Throttled background expand-contract schema migration runner

- **Proposed title**: `feat(id-store): build throttled background expand-contract schema migration runner with watermark checkpoints and rollback`
- **Covers**: `IDEA-0637`
- **Problem statement**: Multi-TB hubs cannot run blocking schema migrations; they need a resumable, watermark-checkpointed background materializer projecting hot subgraphs from v1 to v2 under bounded `QuotaCap` IOPS budgets while preserving original signed v1 bytes and supporting instant rollback by dropping the derived generation.
- **Dedupe evidence**: Checked open graph/store issues (`#21521` covers open versioned schema registry, not the throttled background expand-contract migration runner).
- **Acceptance sketch**:
  1. Implement watermark-checkpointed background projection worker bounded by `QuotaCap` IOPS budgets.
  2. Verify original v1 signed bytes remain untouched and dropping the derived v2 generation rolls back cleanly.

### Packet S4-B: Boundary enforcement (`#5683`), derived-visibility reader profiles, and grant-authority persistence (`#14790`)

- **Proposed title**: `feat(id-core,id-store): implement boundary evidence/enforcement, derived-visibility reader profiles, and grant-authority persistence`
- **Covers**: `IDEA-0158`, `IDEA-0161`, `IDEA-0177`
- **Problem statement**: `boundary.rs:7` stops at declaration records without storage/evidence evaluation/enforcement, `grant_authority.rs:27` is read-only without grant persistence, and store queries lack derived-visibility non-interference tests proving strict readers see identical IDs, counts, cursors, and ranks when protected facts change.
- **Dedupe evidence**: Checked `#21519` (authority-bound `KeysetCursorV2`); `#5683` boundary enforcement, `#14790` grant persistence, and reader-class non-interference proofs remain un-issued.
- **Acceptance sketch**:
  1. Add boundary storage, subject-evidence evaluator, and enforcement hook, plus write persistence in `grant_authority.rs`.
  2. Add property tests asserting strict-reader indistinguishability across stores differing only in protected facts.

### Packet S4-C: Private inbox mailbox profile (scoped authority, deposit/read separation, expiry retention)

- **Proposed title**: `design(id-store,id-sync): specify private inbox mailbox profile with scoped authority, deposit/read separation, and expiry retention`
- **Covers**: `IDEA-0179`
- **Problem statement**: Private messaging needs a formal mailbox profile binding authority to recipient, purpose, expiry, and size/count limits while strictly separating deposit capability from listing/reading and clearing expired pending material under a declared retention rule.
- **Dedupe evidence**: Checked open messaging/store issues; no open issue specifies the private inbox mailbox profile.
- **Acceptance sketch**:
  1. Define capability tokens separating deposit-only from list/read, with expiry and size/count enforcement.
  2. Add retention-sweep tests proving expired pending items are cleared deterministically.

### Packet S4-D: Head-based backlink projections, provenance note forks, and local/cross-store friendly-name resolution

- **Proposed title**: `feat(id-store): implement head-based backlink projections, provenance note forks, and local/cross-store friendly-name resolution`
- **Covers**: `IDEA-0156`, `IDEA-0166`, `IDEA-0167`
- **Problem statement**: Knowledge-layer apps need backlinks computed as head-based projections (never stored copies), first-class note forks carrying provenance links, and ranked local-plus-cross-store friendly-name resolution (`#2259` lineage) with explicit ambiguity rendering states.
- **Dedupe evidence**: `#21508` covers generalized petnames and multi-upstream namespace resolver chains; `IDEA-0156`/`IDEA-0166`/`IDEA-0167` cover per-store friendly-name ambiguity ranking, head-based backlinks, and provenance note forks.
- **Acceptance sketch**:
  1. Implement head-based backlink query projection and provenance-linked note-fork objects.
  2. Add local per-store friendly-name index with ambiguity ranking and cross-store fan-out resolution hook.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0029` | 2 | **Superseded / closed (`#13880`, `#14037` closed)** | Both the unifying epic `#13880` and core graph app `#14037` are now closed. |
     | `IDEA-0156` | 3 | **Clustered -> Packet S4-D** | Backlinks as head-based projections (not stored data) and note forks as first-class graph objects with provenance. |
     | `IDEA-0158` | 3 | **Clustered -> Packet S4-B** | Boundary design later steps (`#5683`): storage, subject evidence evaluation, and enforcement (`boundary.rs:7`). |
     | `IDEA-0161` | 3 | **Clustered -> Packet S4-B** | Derived-visibility profiles per reader class (strict readers observe identical IDs/counts/cursors/rank when stores differ only by protected facts). |
     | `IDEA-0166` | 3 | **Clustered -> Packet S4-D** | Friendly names v2 with cross-store fan-out (`#2259` lineage). |
     | `IDEA-0167` | 3 | **Clustered -> Packet S4-D** | Friendly-name references resolved against a local per-store index with ranked candidates and explicit ambiguity rendering states. |
     | `IDEA-0177` | 3 | **Clustered -> Packet S4-B** | Persist grants in the store layer (`grant_authority.rs:27` currently only reads; later slice of `#14790`). |
     | `IDEA-0179` | 3 | **Clustered -> Packet S4-C** | Private inbox profile (mailbox authority bound to recipient/purpose/expiry/limits, deposit vs list/read separation, expiry clearing). |
     | `IDEA-0568` | 1 | **Deduped -> open `#21519`** | `GraphIndex` retraction table and query integration are tracked in `#21519` (note: secondary covering tables `graph_type_time`, `graph_author_seq`, `graph_willow_3d` should be verified/included in `#21519`). |
     | `IDEA-0637` | 3 | **Clustered -> Packet S4-A** | Throttled background expand-contract migration runner for multi-TB hubs (resumable watermark checkpoints, bounded `QuotaCap` IOPS, original v1 bytes preserved, instant rollback). |
