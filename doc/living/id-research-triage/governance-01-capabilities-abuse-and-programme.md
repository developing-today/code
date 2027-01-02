# Research-Inventory Triage — Governance, Abuse, & Programme Reflection

- **Snapshot commit**: `6eab8fe82a7d5d9487fffc7065b8a9d5181254ee`
- **Generated (UTC)**: `2026-12-10T00:16:04Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: All 5 un-issued `governance` entries + 1 `abuse` entry + 1 `programme` entry from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0477`, `IDEA-0478`, `IDEA-0488`, `IDEA-0508`, `IDEA-0509`, `IDEA-0510`, `IDEA-0523`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21495`, `#21550`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (`2026-12-27`, verified at `1d8725207c`)**: All four entries flagged above as `status=open-issue` without issue links have landed with explicit issue numbers in `pkgs/id/`:
>
> - **`IDEA-0477` & `IDEA-0509` (`#18842`)**: Named governance capability scopes landed in `pkgs/id/crates/id-caps/src/governance.rs` (328 lines; `GovernanceScopes`, `from_role`, `from_names`).
> - **`IDEA-0508` (`#18852`)**: Read-only account governance surface over the keyset chain landed in `pkgs/id/crates/id-directory/src/keyset_explain.rs` (558 lines; `Role`, `Actor`, `TimelineEntry`, `KeysetExplanation`, `KeyPermissions`, `explain`, `permissions_for`).
> - **`IDEA-0510` (`#18853`)**: Typed, validated abuse terms at the grant landed in `pkgs/id/crates/id-caps/src/abuse_terms.rs` (226 lines; `RateTerms`, `AbuseTerms`, `chat_policy`), backed by `pkgs/id/crates/id-caps/tests/wants_protocol_abuse_terms_contract.rs` and wired into `pkgs/id/crates/id-worlds/src/world/journal.rs`.
> - **Still open**: Packet G0-A (`IDEA-0478` Habitat Oracle operator-as-participant tooling) and Packet G0-B (`IDEA-0523` reflection-loop runbook cadence).

## 1. Entry Accounting Table (7 Entries)

| Entry ID    | Tier | Disposition                                           | Target Packet / Existing Issue / Reason                                                                                                                |
| ----------- | ---- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `IDEA-0477` | 2    | **Flagged: `status=open-issue` (backfill TOML link)** | Governance as declared capabilities is marked `status = "open-issue"` without an `issue` number (related to `#21495`); backfill TOML.                  |
| `IDEA-0478` | 3    | **Clustered -> Packet G0-A**                          | Operator-as-participant tooling (Habitat Oracle model: bounded, visible in-world powers distinct from host administration).                            |
| `IDEA-0488` | 2    | **Deduped -> open `#21550`**                          | Moderation apps with a declared mandate are covered by `#21550` (`id.label/1` moderation labeler protocol and composable Level 4 Roc moderation apps). |
| `IDEA-0508` | 2    | **Flagged: `status=open-issue` (backfill TOML link)** | Account governance surface (who can sign, deny, help) is marked `status = "open-issue"` without an `issue` number; backfill TOML.                      |
| `IDEA-0509` | 2    | **Flagged: `status=open-issue` (backfill TOML link)** | World governance as chain events is marked `status = "open-issue"` without an `issue` number (related to `#21495`); backfill TOML.                     |
| `IDEA-0510` | 1    | **Flagged: `status=open-issue` (backfill TOML link)** | Abuse controls at the grant (`abuse`) is marked `status = "open-issue"` without an `issue` number; backfill TOML.                                      |
| `IDEA-0523` | 2    | **Clustered -> Packet G0-B**                          | Institutionalise the reflection loop (`programme`): recurring 3m/1y/2y/5y user-expectation memo folded into each aggregation pass.                     |

## 2. Issue-Ready Packets

### Packet G0-A: Habitat Oracle-style operator-as-participant tooling

- **Proposed title**: `feat(id-worlds): build Habitat Oracle-style operator-as-participant tooling with visible, bounded in-world powers`
- **Covers**: `IDEA-0478`
- **Problem statement**: World operators need a visible in-world participant identity with bounded, journaled intervention powers rather than invisible host-level wizard omnipotence.
- **Sources**: `pkgs/id/book/research/research-history.md (Track A, 2026-12-03)`
- **Acceptance criteria**:
  1. Define the operator-participant capability profile distinct from host admin and verify that all operator interventions appear visibly in the world journal for members.

### Packet G0-B: Institutionalised reflection-loop practice for aggregation passes

- **Proposed title**: `docs(id-programme): institutionalise recurring 3m/1y/2y/5y user-expectation reflection memo in aggregation cadence`
- **Covers**: `IDEA-0523`
- **Problem statement**: Programme priority ordering risks drifting away from routine user expectations unless each aggregation pass produces and folds in a structured horizon reflection memo.
- **Sources**: `pkgs/id/book/research/research-scale-hosting.md (Track H, 2026-12-03)`
- **Acceptance criteria**:
  1. Add a lightweight reflection-memo template and checklist step to the aggregation pass runbook covering 3-month, 1-year, 2-year, and 5-year routine-user expectations.

## Fleet Schedule & CI Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 6 PM-stack process intervals L908–L979, 17 entries; Surface 4 GitHub Actions schedules L768–L887 re-audited at `86564c3742e2`: 105/106 top-level `on.schedule` workflows registered across 201 `.github/workflows/*.yml` files; `.github/workflows/tofu-cloudflare.yml` unregistered in Surface 4).
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../patch-series-exchange.md).
