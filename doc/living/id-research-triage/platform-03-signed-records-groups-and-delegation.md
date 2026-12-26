# Research-Inventory Triage — Platform & Language Part 3: Signed Records, Group Delegation, History, & Audit

- **Snapshot commit**: `2ef13b9bbc30f240ab01d0cdcf7c272167e92957`
- **Generated (UTC)**: `2026-12-09T23:07:08Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 17 un-issued `platform-and-language` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0016`, `IDEA-0017`, `IDEA-0285`, `IDEA-0291`, `IDEA-0295`, `IDEA-0301`, `IDEA-0304`, `IDEA-0305`, `IDEA-0306`, `IDEA-0307`, `IDEA-0310`, `IDEA-0319`, `IDEA-0325`, `IDEA-0333`, `IDEA-0339`, `IDEA-0341`, `IDEA-0343`).
- **Dedupe evidence**: Checked live open GitHub issues (`#3231`, `#3232`, `#9106`, `#2039`, `#21527`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (17 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                       |
| ----------- | ---- | ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0016` | 1    | **Clustered -> Packet P3-A** | One receipt-validation contract (`#3231`/`#3232`) judging every signed artifact kind at receipt, complemented by sign-time refusal.           |
| `IDEA-0017` | 1    | **Clustered -> Packet P3-A** | Signed-record substrate end-to-end slice (`#9106`): one signed record at `id://`, two nodes, and a CLI (`id walk` skeleton).                  |
| `IDEA-0285` | 3    | **Clustered -> Packet P3-B** | Content on removal: keep concurrent content visible by default; hiding requires an explicit flag separate from membership voidness.           |
| `IDEA-0291` | 3    | **Clustered -> Packet P3-C** | Drop use-count bounds from protocol state (non-convergent across partitions); enforce locally at the hosting node.                            |
| `IDEA-0295` | 3    | **Clustered -> Packet P3-B** | Explicit named group removal modes with server-policy defaults rather than implicit remove semantics.                                         |
| `IDEA-0301` | 3    | **Clustered -> Packet P3-D** | Fork quarantine with manager approval (deferred alternative to immediate removal, with fallback timeout).                                     |
| `IDEA-0304` | 3    | **Clustered -> Packet P3-C** | Generic invite delegation with stated depth and leakage bounds aligned with group live-set semantics.                                         |
| `IDEA-0305` | 3    | **Clustered -> Packet P3-B** | Group membership as event-sourced delegation (named removal modes: `revoke`, `transfer`, `keep-prior`, `reassign`; signed narrowing).         |
| `IDEA-0306` | 3    | **Clustered -> Packet P3-B** | Group size warning tiers (96, 128, 1,000) and re-add churn warnings in CLI and web status surfaces.                                           |
| `IDEA-0307` | 3    | **Clustered -> Packet P3-C** | ID-set counting slice (spec §9 item 4, extending §9 item 2 expansion).                                                                        |
| `IDEA-0310` | 3    | **Clustered -> Packet P3-F** | Match attestation and audit v1 (`#2039`): log format, replay validation, cheating signals, mutual concession, offline witness adjudication.   |
| `IDEA-0319` | 3    | **Clustered -> Packet P3-D** | Privacy-aware history response minimum (requested cut, retained range, explicit non-reconstruction reason without leaking inaccessible data). |
| `IDEA-0325` | 3    | **Clustered -> Packet P3-E** | Recovering authority across interrupted effects (durable intent, external effect, readable receipts maintaining exactly-once expectation).    |
| `IDEA-0333` | 3    | **Clustered -> Packet P3-D** | Separate content and authorization positions for historical reads (pre-removal cursor cannot bypass current policy).                          |
| `IDEA-0339` | 3    | **Clustered -> Packet P3-A** | Superseded signed-artifacts reconciliation linking October design clauses to partial-supersession notes before federation reuse.              |
| `IDEA-0341` | 3    | **Clustered -> Packet P3-E** | TUF-style rollback as a newly authorized channel decision naming older verified digest and compatible checkpoint.                             |
| `IDEA-0343` | 3    | **Clustered -> Packet P3-D** | Explicit rejection reasons (`voided`, `waiting`, `frozen`) and frontier-based `as of` views in CLI, explorer, and web UI.                     |

## 2. Issue-Ready Packets

### Packet P3-A: Unified signed-artifact receipt contract, `id walk` substrate slice, and supersession reconciliation

- **Proposed title**: `feat(id-core): enforce unified receipt/sign-time contract (#3231), ship signed-record id walk slice (#9106), and reconcile superseded clauses`
- **Covers**: `IDEA-0016`, `IDEA-0017`, `IDEA-0339`
- **Problem statement**: Signed artifact validation needs one canonical receipt contract paired with sign-time refusal, an end-to-end two-node `id://` signed-record walking skeleton (`#9106`), and explicit cross-links to superseded October signed-artifact clauses.
- **Acceptance criteria**:
  1. Route all signed artifact kinds through one receipt verifier and matching sign-time refusal guard.
  2. Pass the two-node + CLI `id walk` end-to-end slice and annotate superseded clauses in design docs.

### Packet P3-B: Event-sourced group delegation, explicit removal modes, content-keep default, and size warning tiers

- **Proposed title**: `feat(id-groups): implement event-sourced group delegation, named removal modes, keep-by-default content policy, and size warning tiers`
- **Covers**: `IDEA-0305`, `IDEA-0295`, `IDEA-0285`, `IDEA-0306`
- **Problem statement**: Group removal semantics must distinguish `revoke`, `transfer`, `keep-prior`, and `reassign` with server-policy defaults, keep concurrent content visible unless explicitly hidden, and surface 96/128/1,000 size and churn warnings in CLI and web views.
- **Acceptance criteria**:
  1. Model membership changes and narrowing delegations as signed events with explicit named removal modes.
  2. Display 96/128/1,000 size tiers and re-add churn warnings in CLI and web group status views.

### Packet P3-C: Bounded invite delegation, host-local use-count enforcement, and ID-set counting slice

- **Proposed title**: `feat(id-caps,id-groups): bound invite delegation depth/leakage, move use-count bounds host-local, and add ID-set counting (§9 item 4)`
- **Covers**: `IDEA-0304`, `IDEA-0291`, `IDEA-0307`
- **Problem statement**: Protocol-level use-count bounds cannot converge across partitions, invite re-delegation lacks depth/leakage bounds, and ID-set routing omits the §9 item 4 counting slice.
- **Acceptance criteria**:
  1. Drop protocol use-count state in favor of host-local enforcement; enforce invite re-delegation depth and live-set leakage bounds.
  2. Implement the ID-set counting slice (§9 item 4).

### Packet P3-D: Separated content/auth history reads, privacy-aware responses, explicit rejection views, and fork quarantine

- **Proposed title**: `feat(id-store,id-ui): separate content/auth history positions, add privacy-aware history responses, frontier views, and fork quarantine option`
- **Covers**: `IDEA-0333`, `IDEA-0319`, `IDEA-0343`, `IDEA-0301`
- **Problem statement**: Historical reads must evaluate retained content against current authorization policy without leaking inaccessible ranges, show explicit `voided`/`waiting`/`frozen` reasons and frontier `as of` views, and specify optional manager-approved fork quarantine.
- **Acceptance criteria**:
  1. Prevent pre-removal cursors from bypassing current serving policy; return minimal privacy-aware history responses.
  2. Render `voided`/`waiting`/`frozen` reasons in CLI, explorer, and web views; document fork quarantine timeout semantics.

### Packet P3-E: Authority recovery across interrupted effects and TUF-style channel rollback decisions

- **Proposed title**: `feat(id-core,id-caps): add durable-intent receipt recovery across interrupted effects and TUF-style explicit channel rollback decisions`
- **Covers**: `IDEA-0325`, `IDEA-0341`
- **Problem statement**: Interrupted external effects across grant changes risk duplicate execution without durable intent + separate readable receipts, and channel rollbacks must require a newly authorized decision rather than replaying old announcements.
- **Acceptance criteria**:
  1. Verify exactly-once effect accounting across simulated lost response + grant revocation.
  2. Reject stale channel announcements and accept rollbacks only via newly authorized channel decisions naming digest and checkpoint.

### Packet P3-F: Match attestation and audit v1 (`#2039`)

- **Proposed title**: `feat(id-worlds): implement match attestation and audit v1 (log format, replay validation, mutual concession, offline witness)`
- **Covers**: `IDEA-0310`
- **Problem statement**: Competitive multiplayer and offline match play lack a standardized attestation log format, replay verifier, cheating-signal schema, and mutual concession / witness adjudication flow (`#2039`).
- **Acceptance criteria**:
  1. Specify and implement match attestation log v1, replay verification, mutual concession, and offline witness adjudication tests.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0016` | 1 | **Clustered -> Packet P3-A** | One receipt-validation contract (`#3231`/`#3232`) judging every signed artifact kind at receipt, complemented by sign-time refusal. |
     | `IDEA-0017` | 1 | **Clustered -> Packet P3-A** | Signed-record substrate end-to-end slice (`#9106`): one signed record at `id://`, two nodes, and a CLI (`id walk` skeleton). |
     | `IDEA-0285` | 3 | **Clustered -> Packet P3-B** | Content on removal: keep concurrent content visible by default; hiding requires an explicit flag separate from membership voidness. |
     | `IDEA-0291` | 3 | **Clustered -> Packet P3-C** | Drop use-count bounds from protocol state (non-convergent across partitions); enforce locally at the hosting node. |
     | `IDEA-0295` | 3 | **Clustered -> Packet P3-B** | Explicit named group removal modes with server-policy defaults rather than implicit remove semantics. |
     | `IDEA-0301` | 3 | **Clustered -> Packet P3-D** | Fork quarantine with manager approval (deferred alternative to immediate removal, with fallback timeout). |
     | `IDEA-0304` | 3 | **Clustered -> Packet P3-C** | Generic invite delegation with stated depth and leakage bounds aligned with group live-set semantics. |
     | `IDEA-0305` | 3 | **Clustered -> Packet P3-B** | Group membership as event-sourced delegation (named removal modes: `revoke`, `transfer`, `keep-prior`, `reassign`; signed narrowing). |
     | `IDEA-0306` | 3 | **Clustered -> Packet P3-B** | Group size warning tiers (96, 128, 1,000) and re-add churn warnings in CLI and web status surfaces. |
     | `IDEA-0307` | 3 | **Clustered -> Packet P3-C** | ID-set counting slice (spec §9 item 4, extending §9 item 2 expansion). |
     | `IDEA-0310` | 3 | **Clustered -> Packet P3-F** | Match attestation and audit v1 (`#2039`): log format, replay validation, cheating signals, mutual concession, offline witness adjudication. |
     | `IDEA-0319` | 3 | **Clustered -> Packet P3-D** | Privacy-aware history response minimum (requested cut, retained range, explicit non-reconstruction reason without leaking inaccessible data). |
     | `IDEA-0325` | 3 | **Clustered -> Packet P3-E** | Recovering authority across interrupted effects (durable intent, external effect, readable receipts maintaining exactly-once expectation). |
     | `IDEA-0333` | 3 | **Clustered -> Packet P3-D** | Separate content and authorization positions for historical reads (pre-removal cursor cannot bypass current policy). |
     | `IDEA-0339` | 3 | **Clustered -> Packet P3-A** | Superseded signed-artifacts reconciliation linking October design clauses to partial-supersession notes before federation reuse. |
     | `IDEA-0341` | 3 | **Clustered -> Packet P3-E** | TUF-style rollback as a newly authorized channel decision naming older verified digest and compatible checkpoint. |
     | `IDEA-0343` | 3 | **Clustered -> Packet P3-D** | Explicit rejection reasons (`voided`, `waiting`, `frozen`) and frontier-based `as of` views in CLI, explorer, and web UI. |
