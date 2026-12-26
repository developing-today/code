# Research-Inventory Triage — Store & Data Part 5: Worlds, Hosting, & Operations

- **Snapshot commit**: `aadb96b5c734c840c4e6e09b444dee21c3342af9`
- **Generated (UTC)**: `2026-12-09T20:52:02Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `store-and-data` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0031`, `IDEA-0155`, `IDEA-0160`, `IDEA-0162`, `IDEA-0168`, `IDEA-0173`, `IDEA-0180`, `IDEA-0182`, `IDEA-0183`, `IDEA-0186`).
- **Dedupe evidence**: Checked live GitHub issues (`#21542`, `#21503`, `#21453`, `#20627`, `#10697`, `#13744`, `#6284–#6286`) and `pkgs/id/crates/id-sync/src/federation/record_store.rs:87`, `pkgs/id/crates/id-caps/src/world_limits.rs:29`, `pkgs/id/crates/id-worlds/src/host_drill.rs:18`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                                                                        | Target Packet / Existing Issue / Reason                                                                                                                               |
| ----------- | ---- | ---------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0031` | 2    | **Flagged: broad architectural thesis**                                            | High-level thesis ("Roc-defined multiplayer worlds") already decomposed across active `id-worlds` issues (`#21542`, `#21503`, `#21453`).                              |
| `IDEA-0155` | 3    | **Clustered -> Packet S5-D**                                                       | App packaging: `app.toml` v1 manifest schema and `pkgs/id/apps/` folder layout with general+adapter / direct-for-web paths.                                           |
| `IDEA-0160` | 3    | **Clustered -> Packet S5-B**                                                       | Builder and moderator authority through authorised world-session frames with audit journal records and defined denial codes (`#835`).                                 |
| `IDEA-0162` | 3    | **Deduped / already tracked (`#10697`, `#6284–#6286`, `#20627`, `#13744–#13748`)** | Dynamic hosting remainder is explicitly tracked by `#10697`, hosted-worlds v2–v4 (`#6284–#6286`, `#20627`), and `#13744–#13748`.                                      |
| `IDEA-0168` | 3    | **Clustered -> Packet S5-C**                                                       | Host restore-drill scheduling cadence and cross-host adoption of a drilled world (`host_drill.rs:18`, follow-up on `#13744`).                                         |
| `IDEA-0173` | 3    | **Clustered -> Packet S5-B**                                                       | Later-phase charge sites for per-world memory budget (runtime growth, program, transient-peak beyond Phase-2 restore/open in `world_limits.rs:29`).                   |
| `IDEA-0180` | 3    | **Clustered -> Packet S5-B**                                                       | Release promotion evidence per stage (dependency-digest closure, module digest/runtime profile, semantic fixture comparison, staging/activation/journal crash tests). |
| `IDEA-0182` | 3    | **Clustered -> Packet S5-A**                                                       | In-flight save reservations serializing two concurrent writers of one file instead of racing the store.                                                               |
| `IDEA-0183` | 3    | **Clustered -> Packet S5-C**                                                       | Surface ledger depth pass over the 302-surface inventory (client frame/phase state machines, store failure semantics, deployed-help verification).                    |
| `IDEA-0186` | 3    | **Clustered -> Packet S5-A**                                                       | Wire `ConflictStore::expire` into persisted federation `Replica` (`record_store.rs:87`).                                                                              |

## 2. Issue-Ready Packets

### Packet S5-A: Wire `ConflictStore::expire` into persisted federation `Replica` and add concurrent file save reservations

- **Proposed title**: `fix(id-sync,id-store): wire ConflictStore::expire into persisted federation Replica and add concurrent file save reservations`
- **Covers**: `IDEA-0186`, `IDEA-0182`
- **Problem statement**: `ConflictStore::expire` (`record_store.rs:87`) is unreachable through a persisted `Replica` so conflict reports never expire on disk, and concurrent saves to the same file currently race the store instead of serializing via in-flight save reservations.
- **Dedupe evidence**: Checked open sync/store issues; neither `ConflictStore::expire` wiring nor save reservations are filed.
- **Acceptance sketch**:
  1. Expose and schedule `ConflictStore::expire` on persisted `Replica` with persistence tests proving expired reports are removed across restart.
  2. Add in-flight save reservation locking/serialization with a two-writer race test.

### Packet S5-B: Per-world runtime memory charge sites, builder/moderator session frames, and release promotion evidence

- **Proposed title**: `feat(id-worlds,id-caps): add runtime world memory charge sites, authorised builder/moderator frames, and staged release promotion evidence`
- **Covers**: `IDEA-0173`, `IDEA-0160`, `IDEA-0180`
- **Problem statement**: `world_limits.rs:29` enforces memory budgets only at restore/open (not runtime growth, program load, or transient peaks), builder/moderator mutations lack audited world-session frames with typed denial codes (`#835`), and guest release promotion lacks mandatory dependency-digest closure and staging/activation/journal crash tests.
- **Dedupe evidence**: Checked open `id-worlds`/`id-caps` issues (`#21542` covers ECS/zone handoff, not runtime memory charge sites, `#835` session frames, or release promotion crash gates).
- **Acceptance sketch**:
  1. Wire runtime growth, program, and transient-peak charge sites into `world_limits.rs`.
  2. Implement authorised builder/moderator world-session frames with audit journal entries and add the staged release-promotion evidence gate.

### Packet S5-C: Host restore-drill scheduling/cross-host adoption and 302-surface failure-semantics depth pass

- **Proposed title**: `feat(id-worlds): add host restore-drill scheduling/cross-host adoption and 302-surface failure-semantics depth ledger`
- **Covers**: `IDEA-0168`, `IDEA-0183`
- **Problem statement**: `host_drill.rs:18` leaves drill scheduling cadence and cross-host adoption of drilled worlds as follow-ups on `#13744`, and the 302-surface static inventory (`surface-coverage.md`) needs frame/phase state machines, store failure semantics, and deployed-help verification before completeness claims.
- **Dedupe evidence**: Checked `#20627` (live world migration) and `#13744`; drill scheduling cadence, cross-host drilled-world adoption, and the 302-surface depth pass are un-issued.
- **Acceptance sketch**:
  1. Add configurable restore-drill scheduler and cross-host adoption flow on `host_drill.rs`.
  2. Extend `surface-coverage.md` with client state-machine and store failure-semantics columns plus automated `--help` drift checks.

### Packet S5-D: Standardize `app.toml` v1 manifest packaging and `pkgs/id/apps/` adapter layout

- **Proposed title**: `feat(id-cli): standardize app.toml v1 manifest packaging and pkgs/id/apps/ adapter layout`
- **Covers**: `IDEA-0155`
- **Problem statement**: ID apps need one canonical `app.toml` v1 manifest schema and `pkgs/id/apps/` folder layout supporting both general-plus-adapter and direct-for-web rendering paths.
- **Dedupe evidence**: `#21549` adds `[platforms.transport]` to `app.toml` and `#21498` adds `[storage.needs]`; the base `app.toml` v1 folder/adapter packaging validator itself is un-issued.
- **Acceptance sketch**:
  1. Validate `app.toml` v1 schema and `pkgs/id/apps/` layout in `id-cli` with conformance fixtures for both adapter and direct-for-web paths.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0031` | 2 | **Flagged: broad architectural thesis** | High-level thesis ("Roc-defined multiplayer worlds") already decomposed across active `id-worlds` issues (`#21542`, `#21503`, `#21453`). |
     | `IDEA-0155` | 3 | **Clustered -> Packet S5-D** | App packaging: `app.toml` v1 manifest schema and `pkgs/id/apps/` folder layout with general+adapter / direct-for-web paths. |
     | `IDEA-0160` | 3 | **Clustered -> Packet S5-B** | Builder and moderator authority through authorised world-session frames with audit journal records and defined denial codes (`#835`). |
     | `IDEA-0162` | 3 | **Deduped / already tracked (`#10697`, `#6284–#6286`, `#20627`, `#13744–#13748`)** | Dynamic hosting remainder is explicitly tracked by `#10697`, hosted-worlds v2–v4 (`#6284–#6286`, `#20627`), and `#13744–#13748`. |
     | `IDEA-0168` | 3 | **Clustered -> Packet S5-C** | Host restore-drill scheduling cadence and cross-host adoption of a drilled world (`host_drill.rs:18`, follow-up on `#13744`). |
     | `IDEA-0173` | 3 | **Clustered -> Packet S5-B** | Later-phase charge sites for per-world memory budget (runtime growth, program, transient-peak beyond Phase-2 restore/open in `world_limits.rs:29`). |
     | `IDEA-0180` | 3 | **Clustered -> Packet S5-B** | Release promotion evidence per stage (dependency-digest closure, module digest/runtime profile, semantic fixture comparison, staging/activation/journal crash tests). |
     | `IDEA-0182` | 3 | **Clustered -> Packet S5-A** | In-flight save reservations serializing two concurrent writers of one file instead of racing the store. |
     | `IDEA-0183` | 3 | **Clustered -> Packet S5-C** | Surface ledger depth pass over the 302-surface inventory (client frame/phase state machines, store failure semantics, deployed-help verification). |
     | `IDEA-0186` | 3 | **Clustered -> Packet S5-A** | Wire `ConflictStore::expire` into persisted federation `Replica` (`record_store.rs:87`). |
