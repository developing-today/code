# Research-Inventory Triage — Sync & Transport Part 2: Relays, Replicas, & Offline Store-and-Forward

- **Snapshot commit**: `9198bf5c85e48d85a3ad0d3a1af11a8d26623219`
- **Generated (UTC)**: `2026-12-09T21:04:43Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 11 un-issued `sync-and-transport` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0192`, `IDEA-0196`, `IDEA-0197`, `IDEA-0199`, `IDEA-0200`, `IDEA-0201`, `IDEA-0205`, `IDEA-0210`, `IDEA-0211`, `IDEA-0220`, `IDEA-0550`).
- **Dedupe evidence**: Checked live GitHub issues (`#7970`, `#2091`, `#2249`, `#5813`, `#806`, `#4630`, `#21548`) and `pkgs/id/crates/id-worlds/src/world/replication.rs:80`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (11 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                                       |
| ----------- | ---- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0192` | 3    | **Clustered -> Packet Y2-B** | Bounded staged checkpoints so no single journal entry exceeds the replication payload bound (`#4630`).                                                        |
| `IDEA-0196` | 3    | **Deduped -> filed `#7970`** | Per-entry version enforcement at replication accept time (`replication.rs:80`) is explicitly filed as `#7970`.                                                |
| `IDEA-0197` | 3    | **Clustered -> Packet Y2-A** | Five-node gated bridge PoC (`#2249`) around pre-forward relay gate measuring deliveries and duplicates direct vs one-hop.                                     |
| `IDEA-0199` | 3    | **Clustered -> Packet Y2-A** | ID messaging and relay protocol v1 (data lifecycle, fan-out/relay behaviour, live-stream transport class, `#2036`).                                           |
| `IDEA-0200` | 3    | **Clustered -> Packet Y2-A** | ID relay and proxy protocol (`#5813`): lookup service, publish/home relay, and multi-relay operation.                                                         |
| `IDEA-0201` | 3    | **Clustered -> Packet Y2-B** | Journal replication as signed read replicas (`#806`, F12.13) with oversized-checkpoint handling and selectable ack modes.                                     |
| `IDEA-0205` | 3    | **Clustered -> Packet Y2-A** | Multi-hop relay fan-out over `iroh-gossip` broadcast trees with relayed-message envelope and event-chain ordering.                                            |
| `IDEA-0210` | 3    | **Clustered -> Packet Y2-C** | Resolver disclosure fixture (private invite never leaks world ID to browse/search; relay-required mode records zero direct attempts).                         |
| `IDEA-0211` | 3    | **Clustered -> Packet Y2-C** | Route-pair parity oracle across direct peer, encrypted relay, and hosted import/export comparing admitted IDs, projections, verdicts, and blob closure.       |
| `IDEA-0220` | 3    | **Clustered -> Packet Y2-B** | World replication authorization check separate from join/read authorization.                                                                                  |
| `IDEA-0550` | 3    | **Clustered -> Packet Y2-D** | FidoNet/QWK store-and-forward offline sync packet profile (`MSGID`/`SEEN-BY`/`PATH` loop prevention, `.REP` replies) over `IDBUNDLE` + `/id-chained-relay/1`. |

## 2. Issue-Ready Packets

### Packet Y2-A: Messaging & relay protocol v1 (`#2036`, `#5813`), multi-hop `iroh-gossip` fan-out, and 5-node gated bridge PoC (`#2249`)

- **Proposed title**: `feat(id-sync): implement messaging/relay protocol v1 (#2036/#5813), iroh-gossip multi-hop fan-out, and 5-node gated bridge PoC (#2249)`
- **Covers**: `IDEA-0199`, `IDEA-0200`, `IDEA-0205`, `IDEA-0197`
- **Problem statement**: Relay messaging needs one cohesive v1 implementation separating lookup, publish/home, and multi-relay roles (`#5813`), layering multi-hop fan-out over `iroh-gossip` broadcast trees with event-chain ordering, and validated by the `#2249` five-node gated-bridge PoC counting direct vs one-hop deliveries and duplicates.
- **Dedupe evidence**: Checked `#21066` (closed 4-hop `relay_poc` flake fix) and `#21548` (wire envelope `ID-ENV/1`); neither owns `#5813` relay roles or the `#2249` 5-node dual-bridge PoC.
- **Acceptance sketch**:
  1. Implement lookup, publish/home, and multi-relay roles + `iroh-gossip` multi-hop relay envelope.
  2. Add the 5-node gated-bridge PoC test (`E` reachable only through `D`, plus second bridge) asserting delivery/duplicate metrics.

### Packet Y2-B: Signed read-replica journal replication (`#806`), bounded staged checkpoints (`#4630`), and separate replication authorization

- **Proposed title**: `feat(id-worlds): complete signed read-replica journal stream (#806) with bounded staged checkpoints (#4630) and dedicated replication authorization`
- **Covers**: `IDEA-0201`, `IDEA-0192`, `IDEA-0220`
- **Problem statement**: World journal replication (`#806`) needs write-time staged checkpoint bounding (`#4630`) so no entry exceeds replication payload limits, selectable acknowledgement modes, and a dedicated replication authorization check strictly separate from join/read permissions.
- **Dedupe evidence**: `#7970` owns per-entry version check at accept; bounded staged checkpoints (`#4630`) and dedicated replication authorization are un-issued.
- **Acceptance sketch**:
  1. Bound checkpoint entries at write time via staging and add oversized-checkpoint replication tests.
  2. Enforce a separate replication capability/authorization check and prove join/read grants cannot authorize replication.

### Packet Y2-C: Resolver non-disclosure fixture and route-pair parity oracle

- **Proposed title**: `test(id-sync): add resolver non-disclosure fixture and direct/relay/hosted route-pair parity oracle`
- **Covers**: `IDEA-0210`, `IDEA-0211`
- **Problem statement**: We lack two critical black-box sync oracles: (1) a fake-clock resolver fixture proving private invites never query browse/search and relay-required mode attempts zero direct connections, and (2) a route-pair parity oracle proving direct peer, encrypted relay, and hosted import/export yield identical admitted IDs, projections, verdicts, and blob closures.
- **Dedupe evidence**: Checked open sync test issues; neither oracle fixture is filed.
- **Acceptance sketch**:
  1. Implement the fake-clock resolver non-disclosure test (private invite, unlisted announcement, stale registry, relay-required).
  2. Implement the route-pair parity oracle comparing direct, encrypted relay, and hosted import/export on one fixed fixture.

### Packet Y2-D: FidoNet/QWK store-and-forward offline sync packets with cryptographic `SEEN-BY`/`PATH` loop prevention

- **Proposed title**: `feat(id-sync): add FidoNet/QWK store-and-forward offline sync profile (MSGID/SEEN-BY/PATH, .REP replies) over IDBUNDLE and /id-chained-relay/1`
- **Covers**: `IDEA-0550`
- **Problem statement**: Intermittently connected and air-gapped peers need QWK-style per-user unread delta capture / `.REP` signed reply packets with cryptographic `MSGID`/`SEEN-BY`/`PATH` headers over `IDBUNDLE` and `/id-chained-relay/1` for deterministic duplicate coalescing and loop rejection.
- **Dedupe evidence**: Checked open issues (`#2091` federated-delete is landed; no open issue covers FidoNet/QWK store-and-forward packets).
- **Acceptance sketch**:
  1. Define signed `MSGID`/`SEEN-BY`/`PATH` headers and `.REP` reply packet format over `IDBUNDLE` and `/id-chained-relay/1`.
  2. Add multi-hop cycle and duplicate-coalescing tests interoperating with `#2091` federated-delete rules.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0192` | 3 | **Clustered -> Packet Y2-B** | Bounded staged checkpoints so no single journal entry exceeds the replication payload bound (`#4630`). |
     | `IDEA-0196` | 3 | **Deduped -> filed `#7970`** | Per-entry version enforcement at replication accept time (`replication.rs:80`) is explicitly filed as `#7970`. |
     | `IDEA-0197` | 3 | **Clustered -> Packet Y2-A** | Five-node gated bridge PoC (`#2249`) around pre-forward relay gate measuring deliveries and duplicates direct vs one-hop. |
     | `IDEA-0199` | 3 | **Clustered -> Packet Y2-A** | ID messaging and relay protocol v1 (data lifecycle, fan-out/relay behaviour, live-stream transport class, `#2036`). |
     | `IDEA-0200` | 3 | **Clustered -> Packet Y2-A** | ID relay and proxy protocol (`#5813`): lookup service, publish/home relay, and multi-relay operation. |
     | `IDEA-0201` | 3 | **Clustered -> Packet Y2-B** | Journal replication as signed read replicas (`#806`, F12.13) with oversized-checkpoint handling and selectable ack modes. |
     | `IDEA-0205` | 3 | **Clustered -> Packet Y2-A** | Multi-hop relay fan-out over `iroh-gossip` broadcast trees with relayed-message envelope and event-chain ordering. |
     | `IDEA-0210` | 3 | **Clustered -> Packet Y2-C** | Resolver disclosure fixture (private invite never leaks world ID to browse/search; relay-required mode records zero direct attempts). |
     | `IDEA-0211` | 3 | **Clustered -> Packet Y2-C** | Route-pair parity oracle across direct peer, encrypted relay, and hosted import/export comparing admitted IDs, projections, verdicts, and blob closure. |
     | `IDEA-0220` | 3 | **Clustered -> Packet Y2-B** | World replication authorization check separate from join/read authorization. |
     | `IDEA-0550` | 3 | **Clustered -> Packet Y2-D** | FidoNet/QWK store-and-forward offline sync packet profile (`MSGID`/`SEEN-BY`/`PATH` loop prevention, `.REP` replies) over `IDBUNDLE` + `/id-chained-relay/1`. |
