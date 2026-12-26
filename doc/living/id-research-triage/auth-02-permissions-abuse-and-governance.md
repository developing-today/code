# Research-Inventory Triage — Authority & Trust Part 2: Permissions, Abuse Controls, & Governance

- **Snapshot commit**: `84deec1545dadd99c6b1932c19aba97748c154fe`
- **Generated (UTC)**: `2026-12-09T20:25:03Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 14 un-issued `authority-and-trust` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0091`, `IDEA-0095`, `IDEA-0096`, `IDEA-0097`, `IDEA-0102`, `IDEA-0103`, `IDEA-0108`, `IDEA-0109`, `IDEA-0113`, `IDEA-0116`, `IDEA-0548`, `IDEA-0554`, `IDEA-0574`, `IDEA-0598`).
- **Dedupe evidence**: Checked live GitHub issues (`#21488`, `#21495`, `#21527`, `#21470`, `#21550`, `#2723`, `#1067`, `#1063`) and `pkgs/id/crates/id-cli/src/cli/groups.rs:75`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (14 Entries)

| Entry ID    | Tier | Disposition                                 | Target Packet / Existing Issue / Reason                                                                                                                                      |
| ----------- | ---- | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0091` | 3    | **Clustered -> Packet A2-B**                | Comms abuse controls: typed blocks, rate limiters, count-based (never byte-based) per-counterparty caps behind refusal contract.                                             |
| `IDEA-0095` | 3    | **Deduped -> open `#2723`**                 | Grant lifecycle two-phase post/void resolution sweep and §5 revocation enforcement are tracked in `#2723`.                                                                   |
| `IDEA-0096` | 3    | **Clustered -> Packet A2-A**                | `id group join <INVITE>` parses tickets but always fails (CLI-9 stubbed admission).                                                                                          |
| `IDEA-0097` | 3    | **Clustered -> Packet A2-B**                | Guest-burn admission and per-account quotas (`#1067`) with provider use auditable as part of the grant (`#1063`).                                                            |
| `IDEA-0102` | 3    | **Clustered -> Packet A2-C**                | Least-authority denial and revocation proof (optional effect denied/revoked while authorized features continue).                                                             |
| `IDEA-0103` | 3    | **Clustered -> Packet A2-C**                | Local authority decision record (operation category, policy/revocation frontier, grant ref, interval, disposition, private receipt; uniform unavailable to foreign callers). |
| `IDEA-0108` | 3    | **Clustered -> Packet A2-C**                | Permission broadening and revocation oracle (remembered read grant must never silently cover write; delta-only prompt; stable refusal across surfaces).                      |
| `IDEA-0109` | 3    | **Clustered -> Packet A2-C**                | Permission UX: pre-connect disclosure, server-admin grant modes, remembered grants with defined denial semantics.                                                            |
| `IDEA-0113` | 3    | **Clustered -> Packet A2-D**                | Shared threat-list feeds (`FeedHead`/`FeedDelta`), versioned, signed, subscribable, locally overridable, canonicalised subjects & reason codes.                              |
| `IDEA-0116` | 3    | **Clustered -> Packet A2-B**                | Waiting-pool total cap against Sybil floods (bounded rows in memory/disk, refusal policy, restore-on-open pruning).                                                          |
| `IDEA-0548` | 3    | **Deduped -> open `#21488`**                | PennMUSH-style declarative boolean admission locks (`@lock`) and granular `@power` scopes already filed in `#21488`.                                                         |
| `IDEA-0554` | 3    | **Deduped -> open `#21495`**                | `#6015` land/parcel capability domains and LambdaMOO/Habitat world-constitution template already filed in `#21495`.                                                          |
| `IDEA-0574` | 2    | **Deduped -> open `#21527` (and `#21470`)** | Four-layer distributed capability revocation (leases, DCGKA rotation, Willow epoch/prefix overwrite, signed revocations) already filed in `#21527` / `#21470`.               |
| `IDEA-0598` | 2    | **Deduped -> open `#21550`**                | Composable moderation-as-apps and signed `id.label/1` labeler protocol already filed in `#21550`.                                                                            |

## 2. Issue-Ready Packets

### Packet A2-A: Implement group join invitation admission behind CLI-9 stub

- **Proposed title**: `fix(id-cli,id-groups): implement group join invitation admission and membership recording behind CLI-9 stub`
- **Covers**: `IDEA-0096`
- **Problem statement**: `id group join <INVITE>` in `pkgs/id/crates/id-cli/src/cli/groups.rs:75` parses invitation tickets but always fails because invitation admission, network acceptance, and local membership recording are unimplemented (CLI-9).
- **Dedupe evidence**: Checked open group/join issues; no open issue specifically owns removing the CLI-9 stub in `groups.rs:75`.
- **Acceptance sketch**:
  1. Wire ticket verification, group admission handshake, and local membership persistence behind `id group join <INVITE>`.
  2. Add end-to-end CLI tests covering valid invite admission, expired/tampered invite refusal, and duplicate-join idempotency.

### Packet A2-B: Comms abuse controls, waiting-pool Sybil cap, and guest-burn quotas

- **Proposed title**: `feat(id-sync,id-core): enforce comms abuse refusal contract, waiting-pool Sybil total cap, and guest-burn per-account quotas`
- **Covers**: `IDEA-0091`, `IDEA-0116`, `IDEA-0097`
- **Problem statement**: Unbounded waiting-pool rows allow Sybil floods to exhaust memory/disk, comms lacks count-based (never byte-based) per-counterparty caps and typed blocks behind a refusal contract, and fair-use guest-burn admission with per-account quotas and auditable provider grants is not yet enforced end-to-end.
- **Dedupe evidence**: Checked open issues for Sybil waiting-pool cap and comms abuse controls; no active implementation issue covers these caps.
- **Acceptance sketch**:
  1. Enforce a hard total-row cap on the waiting pool in memory and SQLite with deterministic refusal and restore-on-open pruning.
  2. Implement count-based per-counterparty budgets, typed blocks, and guest-burn quota accounting with auditable grant entries.

### Packet A2-C: Permission UX disclosure, broadening/revocation oracle, and local authority decision records

- **Proposed title**: `feat(id): implement permission UX pre-connect disclosure, broadening/revocation oracle, and local authority decision records`
- **Covers**: `IDEA-0102`, `IDEA-0103`, `IDEA-0108`, `IDEA-0109`
- **Problem statement**: Clients need pre-connect permission disclosure and remembered grant modes where a remembered read grant never silently covers a later write request (delta-only escalation), optional effects can be denied/revoked without breaking authorized features, and the producing host records full local authority decision records while returning a uniform unavailable response to foreign callers.
- **Dedupe evidence**: Checked open permission/authority issues; `#21527` covers revocation transport, not client permission UX, delta broadening oracles, or local authority decision records.
- **Acceptance sketch**:
  1. Implement pre-connect disclosure UI/API and delta-only broadening checks with a cross-surface (terminal, GUI, headless) revocation oracle test suite.
  2. Emit local authority decision records (`category`, `frontier`, `grant_ref`, `interval`, `disposition`, `receipt_link`) and verify foreign callers see only uniform unavailable errors.

### Packet A2-D: Shared versioned signed threat-list feeds (`FeedHead`/`FeedDelta`)

- **Proposed title**: `feat(id-core): implement versioned signed threat-list feeds (FeedHead/FeedDelta) with local overrides`
- **Covers**: `IDEA-0113`
- **Problem statement**: Clients need a protocol to subscribe to versioned signed threat-list feeds (`FeedHead`/`FeedDelta`) with canonicalised subjects and reason codes while preserving unconditional local override precedence.
- **Dedupe evidence**: `#21550` covers `id.label/1` moderation labelers for content UI; `IDEA-0113` specifically covers canonicalised threat-list `FeedHead`/`FeedDelta` transport and local override semantics (can interoperate with `#21550`).
- **Acceptance sketch**:
  1. Implement `FeedHead`/`FeedDelta` verification, canonicalised subject matching, and local allow/deny override precedence.
  2. Add unit tests for delta chain continuity, signature failure rejection, and local override precedence.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0091` | 3 | **Clustered -> Packet A2-B** | Comms abuse controls: typed blocks, rate limiters, count-based (never byte-based) per-counterparty caps behind refusal contract. |
     | `IDEA-0095` | 3 | **Deduped -> open `#2723`** | Grant lifecycle two-phase post/void resolution sweep and §5 revocation enforcement are tracked in `#2723`. |
     | `IDEA-0096` | 3 | **Clustered -> Packet A2-A** | `id group join <INVITE>` parses tickets but always fails (CLI-9 stubbed admission). |
     | `IDEA-0097` | 3 | **Clustered -> Packet A2-B** | Guest-burn admission and per-account quotas (`#1067`) with provider use auditable as part of the grant (`#1063`). |
     | `IDEA-0102` | 3 | **Clustered -> Packet A2-C** | Least-authority denial and revocation proof (optional effect denied/revoked while authorized features continue). |
     | `IDEA-0103` | 3 | **Clustered -> Packet A2-C** | Local authority decision record (operation category, policy/revocation frontier, grant ref, interval, disposition, private receipt; uniform unavailable to foreign callers). |
     | `IDEA-0108` | 3 | **Clustered -> Packet A2-C** | Permission broadening and revocation oracle (remembered read grant must never silently cover write; delta-only prompt; stable refusal across surfaces). |
     | `IDEA-0109` | 3 | **Clustered -> Packet A2-C** | Permission UX: pre-connect disclosure, server-admin grant modes, remembered grants with defined denial semantics. |
     | `IDEA-0113` | 3 | **Clustered -> Packet A2-D** | Shared threat-list feeds (`FeedHead`/`FeedDelta`), versioned, signed, subscribable, locally overridable, canonicalised subjects & reason codes. |
     | `IDEA-0116` | 3 | **Clustered -> Packet A2-B** | Waiting-pool total cap against Sybil floods (bounded rows in memory/disk, refusal policy, restore-on-open pruning). |
     | `IDEA-0548` | 3 | **Deduped -> open `#21488`** | PennMUSH-style declarative boolean admission locks (`@lock`) and granular `@power` scopes already filed in `#21488`. |
     | `IDEA-0554` | 3 | **Deduped -> open `#21495`** | `#6015` land/parcel capability domains and LambdaMOO/Habitat world-constitution template already filed in `#21495`. |
     | `IDEA-0574` | 2 | **Deduped -> open `#21527` (and `#21470`)** | Four-layer distributed capability revocation (leases, DCGKA rotation, Willow epoch/prefix overwrite, signed revocations) already filed in `#21527` / `#21470`. |
     | `IDEA-0598` | 2 | **Deduped -> open `#21550`** | Composable moderation-as-apps and signed `id.label/1` labeler protocol already filed in `#21550`. |
