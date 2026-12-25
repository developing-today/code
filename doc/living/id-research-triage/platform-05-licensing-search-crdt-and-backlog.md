# Research-Inventory Triage — Platform & Language Part 5: Licensing, Search, CRDTs, Federation, & Backlog

- **Snapshot commit**: `2ef13b9bbc30f240ab01d0cdcf7c272167e92957`
- **Generated (UTC)**: `2026-12-09T23:07:08Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 16 un-issued `platform-and-language` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0281`, `IDEA-0282`, `IDEA-0283`, `IDEA-0287`, `IDEA-0288`, `IDEA-0302`, `IDEA-0308`, `IDEA-0309`, `IDEA-0312`, `IDEA-0315`, `IDEA-0316`, `IDEA-0323`, `IDEA-0327`, `IDEA-0336`, `IDEA-0337`, `IDEA-0338`).
- **Dedupe evidence**: Checked live open GitHub issues (`#9114`, `#6301`, `#10052`, `#21552`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (16 Entries)

| Entry ID    | Tier | Disposition                            | Target Packet / Existing Issue / Reason                                                                                               |
| ----------- | ---- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0281` | 3    | **Flagged: governance/archive ledger** | Archive disposition ledger covering 2,219 historical paths — documentation/archival governance artifact, not a standalone code issue. |
| `IDEA-0282` | 3    | **Clustered -> Packet P5-D**           | Bloom-filter tail option for large holder announcements without changing the announcement contract.                                   |
| `IDEA-0283` | 3    | **Clustered -> Packet P5-D**           | Commit-signature verification and MST reconstruction option for AT Protocol live follow.                                              |
| `IDEA-0287` | 3    | **Clustered -> Packet P5-B**           | CRDT evaluation per content class (pinned Loro, Yrs/Yjs interop, Automerge conflict history) gated on conflict benchmarks.            |
| `IDEA-0288` | 3    | **Clustered -> Packet P5-E**           | Cross-peer attribution, reputation (V4), and claim-log spam/frivolous-claim rate limits (S1.99).                                      |
| `IDEA-0302` | 3    | **Clustered -> Packet P5-C**           | Full-text search beyond tag name/value live claims.                                                                                   |
| `IDEA-0308` | 3    | **Clustered -> Packet P5-A**           | License detection pipeline, v1 combination incompatibility checker, exception workflow, and enumerated taxonomy.                      |
| `IDEA-0309` | 3    | **Clustered -> Packet P5-A**           | Explicit ingest license statement states (declared, detected, disagreement, unknown) with superseding classifier updates.             |
| `IDEA-0312` | 3    | **Flagged: sequencing principle**      | "Next-stage platform: foundations first, then flexibility" — roadmap principle, not a standalone engineering ticket.                  |
| `IDEA-0315` | 3    | **Flagged: census tracking table**     | Per-issue next-proof routing for 216 census issues (`evidence/issue-routes.csv`) — programme audit table, not a code ticket.          |
| `IDEA-0316` | 3    | **Flagged: resolved scoping decision** | Phase 8 causal-validity-only ruling (no time/witnesses) — closed architectural ruling.                                                |
| `IDEA-0323` | 3    | **Clustered -> Packet P5-H**           | Queue/status label contradiction cleanup across 11 open issues (e.g. `queue/queued` + `status/blocked`).                              |
| `IDEA-0327` | 3    | **Clustered -> Packet P5-C**           | Related path links carried in `hash.metadata` without a separate index (`#9114`).                                                     |
| `IDEA-0336` | 3    | **Clustered -> Packet P5-F**           | Optional build source-map sidecar keyed by module content ID mapping semantic IDs to source anchors for inspectors.                   |
| `IDEA-0337` | 3    | **Clustered -> Packet P5-G**           | Standing approvals for an action class in owner review (`#6301` open question 3).                                                     |
| `IDEA-0338` | 3    | **Clustered -> Packet P5-G**           | Standing-population caps and per-role event-rate budgets for agent profiles (`#10052` §2.5 decision 5).                               |

## 2. Issue-Ready Packets

### Packet P5-A: License detection pipeline, explicit ingest states, taxonomy, and combination checker

- **Proposed title**: `feat(id-ingest): add license detection pipeline, explicit ingest states, enumerated taxonomy, and v1 combination checker`
- **Covers**: `IDEA-0308`, `IDEA-0309`
- **Problem statement**: Uploads lack automated license classification, explicit representation of publisher-declared vs classifier-detected vs disagreement/unknown states, and v1 combination incompatibility checks with override/exception flows.
- **Acceptance criteria**:
  1. Persist distinct ingest license states with superseding classifier revisions (never overwriting publisher declarations).
  2. Enforce v1 combination incompatibility rules over the enumerated taxonomy with auditable exception requests.

### Packet P5-B: Per-content-class CRDT evaluation (Loro, Yrs, Automerge)

- **Proposed title**: `bench(crdt): evaluate pinned Loro, Yrs, and Automerge per content class against representative conflict fixtures`
- **Covers**: `IDEA-0287`
- **Problem statement**: Lifting the B14 CRDT deferral requires measured per-content-class evidence comparing pinned Loro (text/tree), Yrs (Yjs interop), and Automerge (explicit-conflict history).
- **Acceptance criteria**:
  1. Add reproducible conflict-benchmark rows for Loro, Yrs, and Automerge and document per-content-class recommendations.

### Packet P5-C: Full-text search beyond tag claims and `hash.metadata` related path links (`#9114`)

- **Proposed title**: `feat(id-search,id-store): add full-text search beyond tag claims and related path links in hash.metadata (#9114)`
- **Covers**: `IDEA-0302`, `IDEA-0327`
- **Problem statement**: Search currently covers tag name/value live claims only, and hashes cannot point to related paths directly inside `hash.metadata` (`#9114`).
- **Acceptance criteria**:
  1. Index and query full-text content alongside existing tag-claim filters.
  2. Carry related path links in `hash.metadata` without requiring a separate index.

### Packet P5-D: Bloom-filter holder announcement tail and AT Protocol live-follow commit-signature verification

- **Proposed title**: `feat(id-sync,atproto): add Bloom-filter tail option for large holder announcements and ATProto live-follow commit-signature verification`
- **Covers**: `IDEA-0282`, `IDEA-0283`
- **Problem statement**: Large holder announcements need an optional Bloom-filter tail preserving the announcement contract, and AT Protocol live follow needs optional commit-signature/MST verification beyond CID checks.
- **Acceptance criteria**:
  1. Support wire-compatible Bloom-filter tails for large holder announcements.
  2. Add opt-in commit-signature and MST verification mode for AT Protocol live follow.

### Packet P5-E: Cross-peer attribution, V4 reputation, and claim-log spam protection (S1.99)

- **Proposed title**: `design(id-trust): specify V4 cross-peer attribution, reputation, and S1.99 claim-log spam rate limits`
- **Covers**: `IDEA-0288`
- **Problem statement**: Claim logs lack V4 cross-peer attribution, reputation scoring, and S1.99 frivolous-claim spam protection and rate limits.
- **Acceptance criteria**:
  1. Publish the V4/S1.99 threat model, rate-limit parameters, and abuse-mitigation design.

### Packet P5-F: Build source-map sidecar for direct authoring inspectors

- **Proposed title**: `feat(id-worlds): support optional content-ID-keyed build source-map sidecar for direct authoring inspectors`
- **Covers**: `IDEA-0336`
- **Problem statement**: World inspectors cannot map author-declared semantic IDs back to source anchors without an optional build sidecar keyed by module content ID.
- **Acceptance criteria**:
  1. Emit and load optional module-CID-keyed source-map sidecars, degrading cleanly to inspectable target metadata when stale or absent.

### Packet P5-G: Agent profile standing-population caps, per-role rate budgets (`#10052`), and owner-review standing approvals (`#6301`)

- **Proposed title**: `feat(id-worlds,id-caps): add agent standing-population caps/rate budgets (#10052) and evaluate owner-review standing approvals (#6301)`
- **Covers**: `IDEA-0338`, `IDEA-0337`
- **Problem statement**: Agent-majority profiles (`#10052` §2.5) need standing-population caps and per-role event-rate budgets, and `#6301` open question 3 on owner-review standing approvals needs an explicit policy and implementation decision.
- **Acceptance criteria**:
  1. Enforce standing-population caps and per-role event-rate budgets for agent profiles.
  2. Resolve `#6301` open question 3 with explicit scoped standing-approval semantics or a documented refusal rule.

### Packet P5-H: Queue/status label contradiction cleanup

- **Proposed title**: `chore(triage): reconcile contradictory queue/status labels across 11 open issues`
- **Covers**: `IDEA-0323`
- **Problem statement**: Eleven open issues carry mutually contradictory queue and status labels (e.g., `queue/queued` + `status/blocked`, or multi-queue membership), distorting triage queues.
- **Acceptance criteria**:
  1. Audit and reconcile all contradictory queue/status label pairs on open issues.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0281` | 3 | **Flagged: governance/archive ledger** | Archive disposition ledger covering 2,219 historical paths — documentation/archival governance artifact, not a standalone code issue. |
     | `IDEA-0282` | 3 | **Clustered -> Packet P5-D** | Bloom-filter tail option for large holder announcements without changing the announcement contract. |
     | `IDEA-0283` | 3 | **Clustered -> Packet P5-D** | Commit-signature verification and MST reconstruction option for AT Protocol live follow. |
     | `IDEA-0287` | 3 | **Clustered -> Packet P5-B** | CRDT evaluation per content class (pinned Loro, Yrs/Yjs interop, Automerge conflict history) gated on conflict benchmarks. |
     | `IDEA-0288` | 3 | **Clustered -> Packet P5-E** | Cross-peer attribution, reputation (V4), and claim-log spam/frivolous-claim rate limits (S1.99). |
     | `IDEA-0302` | 3 | **Clustered -> Packet P5-C** | Full-text search beyond tag name/value live claims. |
     | `IDEA-0308` | 3 | **Clustered -> Packet P5-A** | License detection pipeline, v1 combination incompatibility checker, exception workflow, and enumerated taxonomy. |
     | `IDEA-0309` | 3 | **Clustered -> Packet P5-A** | Explicit ingest license statement states (declared, detected, disagreement, unknown) with superseding classifier updates. |
     | `IDEA-0312` | 3 | **Flagged: sequencing principle** | "Next-stage platform: foundations first, then flexibility" — roadmap principle, not a standalone engineering ticket. |
     | `IDEA-0315` | 3 | **Flagged: census tracking table** | Per-issue next-proof routing for 216 census issues (`evidence/issue-routes.csv`) — programme audit table, not a code ticket. |
     | `IDEA-0316` | 3 | **Flagged: resolved scoping decision** | Phase 8 causal-validity-only ruling (no time/witnesses) — closed architectural ruling. |
     | `IDEA-0323` | 3 | **Clustered -> Packet P5-H** | Queue/status label contradiction cleanup across 11 open issues (e.g. `queue/queued` + `status/blocked`). |
     | `IDEA-0327` | 3 | **Clustered -> Packet P5-C** | Related path links carried in `hash.metadata` without a separate index (`#9114`). |
     | `IDEA-0336` | 3 | **Clustered -> Packet P5-F** | Optional build source-map sidecar keyed by module content ID mapping semantic IDs to source anchors for inspectors. |
     | `IDEA-0337` | 3 | **Clustered -> Packet P5-G** | Standing approvals for an action class in owner review (`#6301` open question 3). |
     | `IDEA-0338` | 3 | **Clustered -> Packet P5-G** | Standing-population caps and per-role event-rate budgets for agent profiles (`#10052` §2.5 decision 5). |
