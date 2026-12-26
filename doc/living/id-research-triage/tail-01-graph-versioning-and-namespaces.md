# Research-Inventory Triage — Tail Domains: Graph Maintenance, Versioning, & Namespaces

- **Snapshot commit**: `6eab8fe82a7d5d9487fffc7065b8a9d5181254ee`
- **Generated (UTC)**: `2026-12-10T00:16:04Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: All 2 un-issued `graph` entries + 2 `versioning` entries + 1 `namespaces` entry from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0476`, `IDEA-0506`, `IDEA-0507`, `IDEA-0540`, `IDEA-0541`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21470`, `#21508`, `#21519`, `#21460`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (5 Entries)

| Entry ID    | Tier | Disposition                                           | Target Packet / Existing Issue / Reason                                                                                                                                 |
| ----------- | ---- | ----------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0476` | 2    | **Flagged: `status=open-issue` (backfill TOML link)** | Lease namespace and directory registrations (`namespaces`) is marked `status = "open-issue"` without an `issue` number (related to `#21470` / `#21508`); backfill TOML. |
| `IDEA-0506` | 2    | **Flagged: `status=open-issue` (backfill TOML link)** | Journal-format support window in the release manifest (`versioning`) is marked `status = "open-issue"` without an `issue` number; backfill TOML.                        |
| `IDEA-0507` | 2    | **Flagged: `status=open-issue` (backfill TOML link)** | Unknown-schema-version reader contract (`versioning`) is marked `status = "open-issue"` without an `issue` number; backfill TOML.                                       |
| `IDEA-0540` | 2    | **Clustered -> Packet T1-A**                          | Differential projection maintenance over the journal (`graph`): incremental VFS projector diffs unifying live subscriptions and projection machinery.                   |
| `IDEA-0541` | 2    | **Clustered -> Packet T1-B**                          | Query budgets as capability uses (`graph`): declared rows/fan-out/time budgets enforced by the host and journaled as visible capability events.                         |

## 2. Issue-Ready Packets

### Packet T1-A: Differential projection maintenance over the journal

- **Proposed title**: `feat(id-store,id-graph): maintain VFS/graph projections incrementally from journal diffs and unify live subscription machinery`
- **Covers**: `IDEA-0540`
- **Problem statement**: Rebuilding projections from scratch does not scale at world size, and maintaining a separate diff engine for live subscriptions duplicates projection logic.
- **Sources**: `doc/2026-12-03_id-research-phase2-aggregation.md (Phase 2 disposition, 2026-12-03)`
- **Acceptance criteria**:
  1. Refactor `vfs_projector` / `vfs_rebuild` to apply incremental journal diffs and drive live subscriptions from the same diff stream.

### Packet T1-B: Query budgets as enforced, journaled capability uses

- **Proposed title**: `feat(id-graph,id-caps): enforce and journal declared per-query capability budgets (rows scanned, fan-out, time)`
- **Covers**: `IDEA-0541`
- **Problem statement**: Unbounded graph queries can stall hosts silently; every query should carry a declared capability budget whose exhaustion is enforced and journaled as a visible capability event.
- **Sources**: `doc/2026-12-03_id-research-phase2-aggregation.md (Phase 2 disposition, 2026-12-03)`
- **Acceptance criteria**:
  1. Require declared rows-scanned, fan-out, and time budgets on graph query capabilities, enforce hard stops on exhaustion, and emit journaled budget-exhaustion records.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0476` | 2 | **Flagged: `status=open-issue` (backfill TOML link)** | Lease namespace and directory registrations (`namespaces`) is marked `status = "open-issue"` without an `issue` number (related to `#21470` / `#21508`); backfill TOML. |
     | `IDEA-0506` | 2 | **Flagged: `status=open-issue` (backfill TOML link)** | Journal-format support window in the release manifest (`versioning`) is marked `status = "open-issue"` without an `issue` number; backfill TOML. |
     | `IDEA-0507` | 2 | **Flagged: `status=open-issue` (backfill TOML link)** | Unknown-schema-version reader contract (`versioning`) is marked `status = "open-issue"` without an `issue` number; backfill TOML. |
     | `IDEA-0540` | 2 | **Clustered -> Packet T1-A** | Differential projection maintenance over the journal (`graph`): incremental VFS projector diffs unifying live subscriptions and projection machinery. |
     | `IDEA-0541` | 2 | **Clustered -> Packet T1-B** | Query budgets as capability uses (`graph`): declared rows/fan-out/time budgets enforced by the host and journaled as visible capability events. |
