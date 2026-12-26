# Research-Inventory Triage — Scale, Backup, & Accessibility

- **Snapshot commit**: `6eab8fe82a7d5d9487fffc7065b8a9d5181254ee`
- **Generated (UTC)**: `2026-12-10T00:16:04Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: All 5 un-issued `scale` entries + 1 `backup` entry + 1 `accessibility` entry from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0511`, `IDEA-0513`, `IDEA-0516`, `IDEA-0517`, `IDEA-0518`, `IDEA-0519`, `IDEA-0522`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21542`, `#6304`, `#12821`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (7 Entries)

| Entry ID    | Tier | Disposition                                           | Target Packet / Existing Issue / Reason                                                                                                            |
| ----------- | ---- | ----------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0511` | 2    | **Flagged: `status=open-issue` (backfill TOML link)** | Accessibility fixtures as a cross-shell release gate (`accessibility`) is marked `status = "open-issue"` without an `issue` number; backfill TOML. |
| `IDEA-0513` | 1    | **Flagged: `status=open-issue` (backfill TOML link)** | World backup contract with rehearsed restore (`backup`) is marked `status = "open-issue"` without an `issue` number; backfill TOML.                |
| `IDEA-0516` | 1    | **Flagged: `status=open-issue` (backfill TOML link)** | The six-cliff load-test programme (`scale`) is marked `status = "open-issue"` without an `issue` number; backfill TOML.                            |
| `IDEA-0517` | 1    | **Clustered -> Packet S1-A**                          | Measure hot-world fan-out curve at 64/128/256 members under sustained input before raising the 256 active-capability cap.                          |
| `IDEA-0518` | 2    | **Clustered -> Packet S1-B**                          | Empirically derive checkpoint cadence from phase-isolated 10^6–10^7 journal-entry replay benchmarks.                                               |
| `IDEA-0519` | 1    | **Clustered -> Packet S1-C**                          | Two-host-plus-backstop mid-partition blob GC safety proof verifying zero premature collection and content-hash inventory equality.                 |
| `IDEA-0522` | 3    | **Clustered -> Packet S1-D**                          | Stated per-shape budgets for the quiet costs of many small worlds (directory size, backup windows, GC passes).                                     |

## 2. Issue-Ready Packets

### Packet S1-A: Hot-world fan-out curve benchmark (64 / 128 / 256 members)

- **Proposed title**: `perf(id-worlds): measure 64/128/256-member hot-world fan-out and batched-append curve before raising 256 cap`
- **Covers**: `IDEA-0517`
- **Problem statement**: Any proposal to raise the 256 active-capability world cap lacks grounding until per-input fan-out latency and batched journal append throughput are measured at 64, 128, and 256 members.
- **Sources**: `pkgs/id/book/research/research-scale-hosting.md (Track H, 2026-12-03)`
- **Acceptance criteria**:
  1. Add a reproducible 64/128/256-member sustained-input benchmark recording requested vs attained throughput, fan-out percentiles, and cost ceilings.

### Packet S1-B: Replay-driven checkpoint cadence calibration

- **Proposed title**: `perf(id-store): measure phase-isolated 10^6-10^7 journal replay times to calibrate checkpoint cadence`
- **Covers**: `IDEA-0518`
- **Problem statement**: Checkpoint intervals are currently chosen as constants rather than derived from measured restore times across long journals (10^6–10^7 entries).
- **Sources**: `pkgs/id/book/research/research-scale-hosting.md (Track H, 2026-12-03)`
- **Acceptance criteria**:
  1. Benchmark restore latency vs journal length and checkpoint distance in phase-isolated fixtures and derive the documented cadence formula.

### Packet S1-C: Blob GC partition-safety proof harness

- **Proposed title**: `test(id-store): add two-host-plus-backstop mid-partition blob GC safety proof`
- **Covers**: `IDEA-0519`
- **Problem statement**: Optimizing blob GC throughput before proving partition safety risks deleting blobs whose journal references have not yet replicated across a network split.
- **Sources**: `pkgs/id/book/research/research-scale-hosting.md (Track H, 2026-12-03)`
- **Acceptance criteria**:
  1. Implement a two-host-plus-backstop test that runs GC mid-partition, heals the partition, and asserts exact content-hash inventory equality with zero lost live blobs.

### Packet S1-D: Per-shape operational budgets for many small worlds

- **Proposed title**: `docs(id-ops): define per-shape quiet-cost budgets (directory size, backup windows, GC passes) for many small worlds`
- **Covers**: `IDEA-0522`
- **Problem statement**: Costs that scale with world count (directory footprint, backup duration, GC sweep time) grow silently unless bounded by per-shape operational budgets reviewed each aggregation pass.
- **Sources**: `pkgs/id/book/research/research-scale-hosting.md (Track H, 2026-12-03)`
- **Acceptance criteria**:
  1. Publish explicit per-shape budgets for directory size, backup windows, and GC passes alongside the hosting-shape contract (`IDEA-0520`).
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0511` | 2 | **Flagged: `status=open-issue` (backfill TOML link)** | Accessibility fixtures as a cross-shell release gate (`accessibility`) is marked `status = "open-issue"` without an `issue` number; backfill TOML. |
     | `IDEA-0513` | 1 | **Flagged: `status=open-issue` (backfill TOML link)** | World backup contract with rehearsed restore (`backup`) is marked `status = "open-issue"` without an `issue` number; backfill TOML. |
     | `IDEA-0516` | 1 | **Flagged: `status=open-issue` (backfill TOML link)** | The six-cliff load-test programme (`scale`) is marked `status = "open-issue"` without an `issue` number; backfill TOML. |
     | `IDEA-0517` | 1 | **Clustered -> Packet S1-A** | Measure hot-world fan-out curve at 64/128/256 members under sustained input before raising the 256 active-capability cap. |
     | `IDEA-0518` | 2 | **Clustered -> Packet S1-B** | Empirically derive checkpoint cadence from phase-isolated 10^6–10^7 journal-entry replay benchmarks. |
     | `IDEA-0519` | 1 | **Clustered -> Packet S1-C** | Two-host-plus-backstop mid-partition blob GC safety proof verifying zero premature collection and content-hash inventory equality. |
     | `IDEA-0522` | 3 | **Clustered -> Packet S1-D** | Stated per-shape budgets for the quiet costs of many small worlds (directory size, backup windows, GC passes). |
