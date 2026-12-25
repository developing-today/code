# Research-Inventory Triage — Capabilities Part 2: Delegation, Leases, & OCap Models

- **Snapshot commit**: `fda11789d8be868630ee3c46b8b3ef4e1776a406`
- **Generated (UTC)**: `2026-12-09T19:05:29Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 12 un-issued `capabilities` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0023`, `IDEA-0056`, `IDEA-0057`, `IDEA-0063`, `IDEA-0064`, `IDEA-0067`, `IDEA-0073`, `IDEA-0542`, `IDEA-0544`, `IDEA-0545`, `IDEA-0572`, `IDEA-0639`).
- **Dedupe evidence**: Checked GitHub issues (`QuotaCap OR Jini lease OR LeaseMap`, `id-caps OR certification OR attenuation`, `capability id`) and `pkgs/id/crates/id-caps/src/` (`agent_delegation.rs`, `task_delegation.rs`, `account_quota.rs`, `agent_quota_ledger.rs`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (12 Entries)

| Entry ID    | Tier | Disposition                            | Target Packet / Existing Issue / Reason                                                                                                                  |
| ----------- | ---- | -------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0023` | 2    | **Deduped -> open `#21527`**           | Decentralised capabilities (OCapN/keyhive direction) is concretely tracked in `#21527` (`IdCapChain v2` + `id-willow/v1` / Meadowcap + `delegation.rs`). |
| `IDEA-0056` | 3    | **Clustered -> Packet C2-A**           | Attenuated capabilities (delegation only narrows, never widens) across world and agent delegation (`agent_delegation.rs`, `task_delegation.rs`).         |
| `IDEA-0057` | 3    | **Clustered -> Packet C2-A**           | Bounded offline delegation exposure interval communicated per capability and resource class.                                                             |
| `IDEA-0063` | 3    | **Deduped -> open `#21527`**           | Capability-style friend and document authorization (keyhive/p2panda research) is subsumed by `#21527`.                                                   |
| `IDEA-0064` | 3    | **Flagged: watched candidate (defer)** | OCapN/CapTP bridge spike (`#6014`) is explicitly marked "without adoption" in the inventory; keep as a watched research note until `#21527` lands.       |
| `IDEA-0067` | 3    | **Clustered -> Packet C2-C**           | Diagnostic envelope with strict field allowlist (no resource names, payloads, or bearer grants).                                                         |
| `IDEA-0073` | 3    | **Clustered -> Packet C2-D**           | Knowledge-layer sharing & permissions (read inheritance, separate edit/admin rights, locator links vs capabilities).                                     |
| `IDEA-0542` | 2    | **Deduped -> open `#21470`**           | Unified Jini-style distributed leasing (`id-lease`, `Lease.DURATION`, `LeaseMap`) is already filed as `#21470`.                                          |
| `IDEA-0544` | 3    | **Deduped -> open `#21477`**           | KeyKOS Factory discreetness verifier & transitive Sense-Key read-only attenuation is already filed as `#21477`.                                          |
| `IDEA-0545` | 3    | **Deduped -> open `#21479`**           | E-style Membrane transitive deep revocation across embedded sub-worlds and bridges is already filed as `#21479`.                                         |
| `IDEA-0572` | 1    | **Deduped -> open `#21527`**           | `IdCapChain v2` and `id-willow/v1` profile unifying p2panda, Willow 3D areas, Meadowcap, and `delegation.rs` is already filed as `#21527`.               |
| `IDEA-0639` | 2    | **Clustered -> Packet C2-B**           | Six-vector attenuatable and leasable `QuotaCap` capability tokens with DRF scheduling (depends on `#21470`).                                             |

## 2. Issue-Ready Packets

### Packet C2-A: Monotonic delegation attenuation invariants and offline revocation exposure bounds

- **Proposed title**: `impl(id-caps): enforce monotonic delegation attenuation and surface bounded offline exposure intervals`
- **Covers**: `IDEA-0056`, `IDEA-0057`
- **Problem statement**: `agent_delegation.rs` and `task_delegation.rs` model delegated authority, but two cross-cutting guarantees need explicit enforcement and product surfacing: proving that every delegation chain monotonically narrows authority (never widens) across both world and agent delegation, and quantifying the offline post-revocation exposure interval per capability and resource class.
- **Dedupe evidence**: Checked open issues (`#21470` covers Jini leasing, `#21527` covers `IdCapChain v2`, `#21479` covers membranes); no open issue covers per-capability offline exposure interval reporting or a unified attenuation-narrowing property suite.
- **Acceptance sketch**:
  1. Add property tests proving delegation composition is strictly non-widening across all capability parameters.
  2. Attach a machine-readable `offline_exposure_bound` metadata field per capability class for UI/operator disclosure.

### Packet C2-B: Six-vector attenuatable and leasable `QuotaCap` tokens with DRF scheduling

- **Proposed title**: `feat(id-caps): implement six-vector attenuatable QuotaCap tokens with Jini leases and DRF scheduling`
- **Covers**: `IDEA-0639`
- **Problem statement**: Static server-only quota structs (`account_quota.rs`, `agent_quota_ledger.rs`) cannot be safely sub-delegated to child worlds or agents. Replacing them with signed, monotonically attenuatable, Jini-leased `QuotaCap` tokens across CPU fuel, peak memory, storage bytes, journal append rate, egress, and concurrency enables Dominant Resource Fairness (DRF) scheduling.
- **Dedupe evidence**: Searched `QuotaCap OR Jini lease OR LeaseMap`; `#21470` owns the underlying `id-lease` primitive, while no open issue owns `QuotaCap` six-vector tokens or DRF scheduling.
- **Acceptance sketch**:
  1. Define the signed 6-vector `QuotaCap` token and attenuation rules (strictly `<=` on all 6 dimensions), building on `#21470`.
  2. Wire DRF scheduler accounting against active `QuotaCap` leases with deterministic exhaustion refusals.

### Packet C2-C: Privacy-preserving diagnostic envelope with strict field allowlist

- **Proposed title**: `impl(id-caps): add allowlisted diagnostic envelope excluding resource names, payloads, and bearer grants`
- **Covers**: `IDEA-0067`
- **Problem statement**: Support and telemetry exports risk leaking sensitive resource names, payloads, or bearer capability tokens. A typed diagnostic envelope recording only operation category, capability class, app version, outcome, evidence source, and time interval guarantees safe diagnostics by construction.
- **Dedupe evidence**: Checked open issues for `capability id` and `id-caps`; no open issue covers a capability diagnostic allowlist envelope.
- **Acceptance sketch**:
  1. Define a closed-schema `DiagnosticEnvelope` struct in `id-caps` with no free-form payload or secret fields.
  2. Add serialization tests proving bearer tokens and resource names cannot be serialized into diagnostic exports.

### Packet C2-D: Knowledge-layer sharing and permission semantics (locators vs capabilities)

- **Proposed title**: `design(id-caps): define knowledge-layer sharing, read inheritance, and locator-vs-capability separation`
- **Covers**: `IDEA-0073`
- **Problem statement**: Knowledge-layer sharing requires read policies with inheritance, distinct edit vs access-administration rights, team/workspace/guest roles, and an explicit rule that links act only as locators rather than ambient bearer capabilities.
- **Dedupe evidence**: Checked open issues (`#14037` and `#13880` cover the core graph app and URIs/transclusion, not the formal knowledge-layer permission model).
- **Acceptance sketch**:
  1. Specify inheritance, edit/admin separation, and guest scoping in `pkgs/id/book/design/knowledge-layer.md`.
  2. Add capability-check tests confirming a locator link alone never grants read or edit access.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0023` | 2 | **Deduped -> open `#21527`** | Decentralised capabilities (OCapN/keyhive direction) is concretely tracked in `#21527` (`IdCapChain v2` + `id-willow/v1` / Meadowcap + `delegation.rs`). |
     | `IDEA-0056` | 3 | **Clustered -> Packet C2-A** | Attenuated capabilities (delegation only narrows, never widens) across world and agent delegation (`agent_delegation.rs`, `task_delegation.rs`). |
     | `IDEA-0057` | 3 | **Clustered -> Packet C2-A** | Bounded offline delegation exposure interval communicated per capability and resource class. |
     | `IDEA-0063` | 3 | **Deduped -> open `#21527`** | Capability-style friend and document authorization (keyhive/p2panda research) is subsumed by `#21527`. |
     | `IDEA-0064` | 3 | **Flagged: watched candidate (defer)** | OCapN/CapTP bridge spike (`#6014`) is explicitly marked "without adoption" in the inventory; keep as a watched research note until `#21527` lands. |
     | `IDEA-0067` | 3 | **Clustered -> Packet C2-C** | Diagnostic envelope with strict field allowlist (no resource names, payloads, or bearer grants). |
     | `IDEA-0073` | 3 | **Clustered -> Packet C2-D** | Knowledge-layer sharing & permissions (read inheritance, separate edit/admin rights, locator links vs capabilities). |
     | `IDEA-0542` | 2 | **Deduped -> open `#21470`** | Unified Jini-style distributed leasing (`id-lease`, `Lease.DURATION`, `LeaseMap`) is already filed as `#21470`. |
     | `IDEA-0544` | 3 | **Deduped -> open `#21477`** | KeyKOS Factory discreetness verifier & transitive Sense-Key read-only attenuation is already filed as `#21477`. |
     | `IDEA-0545` | 3 | **Deduped -> open `#21479`** | E-style Membrane transitive deep revocation across embedded sub-worlds and bridges is already filed as `#21479`. |
     | `IDEA-0572` | 1 | **Deduped -> open `#21527`** | `IdCapChain v2` and `id-willow/v1` profile unifying p2panda, Willow 3D areas, Meadowcap, and `delegation.rs` is already filed as `#21527`. |
     | `IDEA-0639` | 2 | **Clustered -> Packet C2-B** | Six-vector attenuatable and leasable `QuotaCap` capability tokens with DRF scheduling (depends on `#21470`). |
