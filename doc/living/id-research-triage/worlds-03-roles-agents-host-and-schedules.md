# Research-Inventory Triage — Worlds & Runtime Part 3: Roles, Agents, Host Surfaces, & Schedules

- **Snapshot commit**: `d1e7f23763b0c44ba2925e671ee868f507f3840c`
- **Generated (UTC)**: `2026-12-09T21:49:10Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 11 un-issued `worlds-and-runtime` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0245`, `IDEA-0246`, `IDEA-0247`, `IDEA-0250`, `IDEA-0253`, `IDEA-0256`, `IDEA-0257`, `IDEA-0262`, `IDEA-0270`, `IDEA-0272`, `IDEA-0274`).
- **Dedupe evidence**: Checked live open GitHub issues (`#13237`, `#6301`, `#6302`, `#3397`, `#21495`) and `pkgs/id/crates/id-caps/src/world_manifest.rs:74`, `pkgs/id/crates/id-worlds/src/host.rs:26`, `pkgs/id/src/hosted_world_partition.rs:155`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (11 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                               |
| ----------- | ---- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0245` | 3    | **Clustered -> Packet W3-A** | Wire executor admin role path so manifest `[role_config]` `SetRoles` applies (`world_manifest.rs:74`, `#13237`).                                      |
| `IDEA-0246` | 3    | **Clustered -> Packet W3-B** | Agent listing suspension semantics (3 independent records: service offer, per-registry suspension/delisting, world delegation at listing head).       |
| `IDEA-0247` | 3    | **Clustered -> Packet W3-B** | Agents as citizens (Gen 2 `#6301`): world-owned versioned roles, explicit revocable grants, persistent per-(agent,world) quota ledgers.               |
| `IDEA-0250` | 3    | **Clustered -> Packet W3-C** | Authenticated read-only world host view for operators without joining or holding write authority.                                                     |
| `IDEA-0253` | 3    | **Clustered -> Packet W3-B** | Curator accountability in v2 registry search (world key, sequence, curator key/action, union inclusion basis, signed reason-category tombstones).     |
| `IDEA-0256` | 3    | **Clustered -> Packet W3-C** | Enable hosted guest-grant seam (`hosted_world_partition.rs:155`) once `#3397` guest-membership policy settles.                                        |
| `IDEA-0257` | 3    | **Clustered -> Packet W3-C** | Host serve-attach (network clients reaching started worlds) and `id host` CLI surface (`host.rs:26`).                                                 |
| `IDEA-0262` | 3    | **Clustered -> Packet W3-A** | Manifest `[role_config]` `SetRoles` wire executor refusal removal (`#13237`, companion to `IDEA-0245`).                                               |
| `IDEA-0270` | 3    | **Clustered -> Packet W3-D** | Recurring and cross-world scheduled events under explicit bounded cross-world grant shapes.                                                           |
| `IDEA-0272` | 3    | **Clustered -> Packet W3-B** | Shared agent worlds (Gen 3 `#6302`): coordination only as ordinary audited world actions, task-reference handoffs without inter-agent authority flow. |
| `IDEA-0274` | 3    | **Clustered -> Packet W3-D** | Signed friendship/removal artifacts anchored on each account's home server for cross-world access.                                                    |

## 2. Issue-Ready Packets

### Packet W3-A: Wire `SetRoles` admin role path on the wire executor (`#13237`)

- **Proposed title**: `feat(id-caps,id-worlds): implement SetRoles admin role path on wire executor for manifest [role_config] (#13237)`
- **Covers**: `IDEA-0245`, `IDEA-0262`
- **Problem statement**: `world_manifest.rs:74` plans `[role_config]` as a reported-only `SetRoles` step and the wire executor refuses `SetRoles` in apply because no admin role path exists yet (`#13237`).
- **Dedupe evidence**: Checked open issues; `#13237` is referenced in docs as the target design, and wiring `SetRoles` end-to-end remains un-implemented.
- **Acceptance sketch**:
  1. Add the authenticated admin role path on the wire executor and execute `SetRoles` during manifest apply.
  2. Add authorization tests proving non-admin callers are rejected while valid admin applies update world roles atomically.

### Packet W3-B: Agent citizen governance (`#6301`/`#6302`), listing suspension semantics, and curator-accountable registry search

- **Proposed title**: `feat(id-worlds): implement agent citizen quota ledgers (#6301/#6302), 3-record listing suspension, and curator-accountable registry search`
- **Covers**: `IDEA-0246`, `IDEA-0247`, `IDEA-0253`, `IDEA-0272`
- **Problem statement**: Agents in worlds need persistent per-(agent,world) quota ledgers that survive reconnect (`#6301`), task-board-only coordination without inter-agent delegation (`#6302`), three-record listing suspension blocking new hires even from stale mirrors, and v2 registry search displaying curator key/action, union inclusion basis, and signed reason-category tombstones.
- **Dedupe evidence**: `#10665` covers host trust boundaries; persistent per-(agent,world) quota ledgers, 3-record suspension, and curator-accountable search are un-issued.
- **Acceptance sketch**:
  1. Persist per-(agent,world) quota ledgers across sessions and enforce audited world-action-only task handoffs.
  2. Enforce 3-record suspension checks on agent hire and surface curator attribution + signed tombstones in v2 registry search.

### Packet W3-C: Host `serve-attach` + `id host` CLI, read-only operator view, and hosted guest-grant seam (`#3397`)

- **Proposed title**: `feat(id-worlds): add host serve-attach, id host CLI, read-only operator view, and configurable hosted guest-grant seam (#3397)`
- **Covers**: `IDEA-0257`, `IDEA-0250`, `IDEA-0256`
- **Problem statement**: `host.rs:26` lacks network `serve-attach` and the `id host` CLI surface, operators lack an authenticated read-only world inspection view without write authority, and `hosted_world_partition.rs:155` hard-codes guest-grant policy to `Disabled` pending `#3397`.
- **Dedupe evidence**: `#21492` covers interactive Smalltalk/Masterscope graph inspection; `host.rs:26` `serve-attach`/`id host` CLI, operator read-only host view, and `#3397` guest-grant policy switch remain un-issued.
- **Acceptance sketch**:
  1. Implement `serve-attach`, `id host` CLI verbs, and an authenticated read-only operator view endpoint.
  2. Make hosted guest-grant policy configurable (defaulting fail-closed) once `#3397` policy rules are finalized.

### Packet W3-D: Recurring/cross-world scheduled events and signed home-server friendship/removal artifacts

- **Proposed title**: `feat(id-worlds,id-core): add bounded recurring/cross-world scheduled events and signed home-server friendship/removal artifacts`
- **Covers**: `IDEA-0270`, `IDEA-0274`
- **Problem statement**: Worlds need durable, bounded recurring and cross-world scheduled events governed by explicit cross-world grants, alongside signed friendship and removal artifacts anchored on each account's home server for cross-world social checks.
- **Dedupe evidence**: Checked open issues; neither recurring cross-world schedules nor signed home-server friendship/removal artifacts are filed.
- **Acceptance sketch**:
  1. Implement bounded recurring schedule triggers with explicit cross-world grant verification and cancellation.
  2. Define signed friend/unfriend artifacts anchored on home servers with revocation propagation tests.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0245` | 3 | **Clustered -> Packet W3-A** | Wire executor admin role path so manifest `[role_config]` `SetRoles` applies (`world_manifest.rs:74`, `#13237`). |
     | `IDEA-0246` | 3 | **Clustered -> Packet W3-B** | Agent listing suspension semantics (3 independent records: service offer, per-registry suspension/delisting, world delegation at listing head). |
     | `IDEA-0247` | 3 | **Clustered -> Packet W3-B** | Agents as citizens (Gen 2 `#6301`): world-owned versioned roles, explicit revocable grants, persistent per-(agent,world) quota ledgers. |
     | `IDEA-0250` | 3 | **Clustered -> Packet W3-C** | Authenticated read-only world host view for operators without joining or holding write authority. |
     | `IDEA-0253` | 3 | **Clustered -> Packet W3-B** | Curator accountability in v2 registry search (world key, sequence, curator key/action, union inclusion basis, signed reason-category tombstones). |
     | `IDEA-0256` | 3 | **Clustered -> Packet W3-C** | Enable hosted guest-grant seam (`hosted_world_partition.rs:155`) once `#3397` guest-membership policy settles. |
     | `IDEA-0257` | 3 | **Clustered -> Packet W3-C** | Host serve-attach (network clients reaching started worlds) and `id host` CLI surface (`host.rs:26`). |
     | `IDEA-0262` | 3 | **Clustered -> Packet W3-A** | Manifest `[role_config]` `SetRoles` wire executor refusal removal (`#13237`, companion to `IDEA-0245`). |
     | `IDEA-0270` | 3 | **Clustered -> Packet W3-D** | Recurring and cross-world scheduled events under explicit bounded cross-world grant shapes. |
     | `IDEA-0272` | 3 | **Clustered -> Packet W3-B** | Shared agent worlds (Gen 3 `#6302`): coordination only as ordinary audited world actions, task-reference handoffs without inter-agent authority flow. |
     | `IDEA-0274` | 3 | **Clustered -> Packet W3-D** | Signed friendship/removal artifacts anchored on each account's home server for cross-world access. |
