# pkgs/id Ingress-Path Census — Part 4: Worlds & Events Surfaces

- **Snapshot commit**: `a403639abde997202067f6d84122eee251e46386`
- **Generated (UTC)**: `2026-12-09T18:38:33Z`
- **Tracking**: Refs #20791, Refs #10192, Refs #20785
- **Method**: Derived from `pkgs/id/crates/id-worlds/src/` and `pkgs/id/crates/id-events/src/`, cross-referenced against `pkgs/id/tests/operation-path-inventory.md` (`P-WR-02`, `P-WR-03`) and `pkgs/id/crates/id-store/src/admission.rs`.

## 1. `crates/id-worlds` Ingress Paths (Beyond `P-WR-03` `FileJournal`)

`P-WR-03` inventories only `crates/id-worlds/src/world_store.rs :: FileJournal` (status `partial`, with `WorldJournalAdmission` at line 2249). The following distinct data-ingress and mutation surfaces exist in `id-worlds` without inventory rows:

| Path | Code location (verified at `a403639abd`) | Store / state reached | `AdmissionPipeline` adapter? | Inventory row? | Tests present? | Follow-up disposition |
| --- | --- | --- | --- | --- | --- | --- |
| World export bundle import | `crates/id-worlds/src/world_export.rs:620` (`import_world`), `:701` (`import_world_from_file`) | World store & journal hydrated from archive | **No** | **No** | Unit tests in `world_export.rs` | File issue: route world import/template/restore through `AdmissionPipeline` (`WorldJournalAdmission`) and add inventory row. |
| World template import | `crates/id-worlds/src/world_template.rs:455` (`import_template`), `world_store/template.rs:140` (`create_world_from_template`) | Newly materialized world store | **No** | **No** | Unit tests in `world_template.rs` | Same follow-up issue as world export import. |
| World host import & restore | `crates/id-worlds/src/host.rs:1664` (`import`), `:2072` (`restore`), `:1527` (`admit_create`) | Host catalog & restored world state | **No** (custom `admit_create` capacity check) | **No** | Unit tests in `host.rs` | Same follow-up issue as world export import. |
| World replication frame receiver | `crates/id-worlds/src/world/replication_receiver.rs:374` (`accept_frame`), `world/replication.rs:1031` (`accept`), `world_replication_net.rs:665` (`sync_replica_once`) | Replica world journal & state | **No** | **No** | Unit tests in `replication_receiver.rs` and `replication.rs` | File issue: wire replica frame acceptance through `AdmissionPipeline` and add inventory row. |
| Replica spectator lease admission | `crates/id-worlds/src/world/admission_lease.rs:298` (`ReplicaAdmissionGate::admit`) | Replica session / lease state | Separate domain gate (`ReplicaAdmissionGate`, line 264) | **No** | Unit tests in `admission_lease.rs` | Document relationship to `AdmissionPipeline` and add inventory row if persisted. |
| Signed world moves ingest | `crates/id-worlds/src/world/core/operations.rs:1618` (`ingest_signed_moves`), `:1586` (`input_signed`) | World operation state / journal | **No** | **No** | Exercised via world core tests (no dedicated bypass test) | File issue: wire signed-move ingestion through `WorldJournalAdmission` / `AdmissionPipeline`. |
| World intent submission | `crates/id-worlds/src/world_intent.rs:310` (`submit`), `:322` (`submit_doc`), `:412` (`submit_function_tick`) | World state mutations & document writes | **No** | **No** | Unit tests in `world_intent.rs` | File issue: add inventory row and evaluate pipeline gating for external world intents. |
| Program registry & gallery publish | `crates/id-worlds/src/program_registry.rs:241` (`publish`), `program_registry_net.rs:491` (`publish`), `program_gallery.rs:366` (`publish`) | Published program bundles & gallery catalog | **No** (custom `program_gallery_admission::Admission`, line 357) | **No** | Unit tests in `program_registry.rs` and `program_gallery.rs` | File issue: reconcile `program_gallery_admission::Admission` with `AdmissionPipeline` and add inventory row. |
| World SSH & Telnet network servers | `crates/id-worlds/src/world_ssh.rs:234` (`serve`), `world_telnet.rs:370` (`serve_telnet`) | Interactive remote sessions driving world input | **No** | **No** | Unit tests in `world_ssh.rs` and `world_telnet.rs` | Document as transport ingress feeding world session/intent layer; enforce gate at session/intent boundary. |

## 2. `crates/id-events` Surfaces Beyond `P-WR-02`

`P-WR-02` marks `crates/id-events/src/event_store/ingest.rs :: ingest` as `gated` via `EventsAdmission`, `LocalEvents`, `SyncAdmission`, and `BridgeBatchAdmission`. Three additional ingress modules in `id-events` were checked:

| Path | Code location (verified at `a403639abd`) | Store / state reached | `AdmissionPipeline` adapter? | Inventory row? | Tests present? | Follow-up disposition |
| --- | --- | --- | --- | --- | --- | --- |
| Graph append admission | `crates/id-events/src/graph_admission.rs:63` (`AppendAdmission::submit`) | Event graph append policy check | **No** (standalone `AdmissionPolicy` struct, line 15) | **No** | No unit tests in `graph_admission.rs` | File issue: clarify whether `graph_admission` feeds `EventsAdmission` or represents a separate uninventoried path; add tests. |
| Peer event sync | `crates/id-events/src/event_sync.rs:226` (`sync_with_peer`), `:245` (`sync_with_peer_checked`) | Local `EventStore` synced from peer | **No** (`AdmissionPipeline` not referenced in `event_sync.rs`) | Not listed in `P-WR-02` or `P-SY-01` | Unit tests in `event_sync.rs` | File issue: verify whether `event_sync.rs` bypasses `EventsAdmission` / `SyncAdmission` and migrate or deprecate. |
| Attestation v1 tracking ingest | `crates/id-events/src/attestation/v1/tracking.rs:156` (`ingest`) | Attestation tracking state | **No** | **No** | Unit tests in `tracking.rs` | Evaluate in follow-up issue: add inventory row if externally-originated attestations bypass `EventsAdmission`. |
