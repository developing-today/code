# Research-Inventory Triage — Graph & Query Part 2: Schemas, Lenses, Event Checkpoints, & App Surfaces

- **Snapshot commit**: `842e72beb09933678e9dfb5527f51ae56abf1851`
- **Generated (UTC)**: `2026-12-09T23:42:56Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `graph-and-query` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0231`, `IDEA-0232`, `IDEA-0234`, `IDEA-0236`, `IDEA-0241`, `IDEA-0242`, `IDEA-0243`, `IDEA-0244`, `IDEA-0569`, `IDEA-0636`).
- **Dedupe evidence**: Checked live open GitHub issues (`#2240`, `#6439`, `#2031`, `#3788`, `#6377`, `#6381`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                 |
| ----------- | ---- | ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0231` | 3    | **Clustered -> Packet G2-D** | Explicit embedder compatibility boundary with minimal headless graph-snapshot + renderer consumer fixture.                              |
| `IDEA-0232` | 3    | **Clustered -> Packet G2-D** | First app (`#2031`) composing reusable slices (durable generic event bodies, did-it schema/evaluator `#3788`).                          |
| `IDEA-0234` | 3    | **Clustered -> Packet G2-C** | Full-fidelity knowledge interchange and export carrying revisions, links, and provenance (`#6439`).                                     |
| `IDEA-0236` | 3    | **Clustered -> Packet G2-E** | IRC-first chat on ID (channels as graph-linked objects, signed 1:1 envelopes, dedicated chat ALPN).                                     |
| `IDEA-0241` | 3    | **Clustered -> Packet G2-E** | Roclet reactive notebooks as an ID app (authoritative source/attachments/dependency hashes + pinned guest recomputation).               |
| `IDEA-0242` | 3    | **Clustered -> Packet G2-C** | Session headers and segment checkpoints in the event graph (`#2240`).                                                                   |
| `IDEA-0243` | 3    | **Clustered -> Packet G2-A** | Versioned schema registry (`succeeds` edges for same-schema; signed provenance derivatives for cross-schema migration).                 |
| `IDEA-0244` | 3    | **Clustered -> Packet G2-F** | Web asset embedding decision for `#6377`/`#6381` (compile-time `web/dist` vs runtime) + Atlas file-tag wiring.                          |
| `IDEA-0569` | 2    | **Clustered -> Packet G2-A** | External typed object/entity/link creation pipeline with `AppendAdmission` schema validation and watcher fan-out.                       |
| `IDEA-0636` | 2    | **Clustered -> Packet G2-B** | Content-addressed bidirectional schema lens runtime (Cambria lineage: rename/add/remove/hoist/plunge/wrap/convert, BLAKE3 `lens_hash`). |

## 2. Issue-Ready Packets

### Packet G2-A: Versioned schema registry and external typed `GraphRecord` write pipeline (`AppendAdmission`)

- **Proposed title**: `feat(id-core): add versioned schema registry and capability-scoped AppendAdmission typed GraphRecord write pipeline`
- **Covers**: `IDEA-0569`, `IDEA-0243`
- **Problem statement**: External apps, CLI tools, and agents lack one schema-validated write API (`AppendAdmission`) with watcher fan-out, and cross-schema migrations need signed provenance derivatives distinct from same-schema `succeeds` edges.
- **Acceptance criteria**:
  1. Implement the versioned schema registry and `AppendAdmission` typed entity/link write pipeline with watcher notifications.

### Packet G2-B: Content-addressed bidirectional schema lens runtime (Cambria lineage)

- **Proposed title**: `feat(id-schema): build pure bidirectional schema lens runtime addressed by BLAKE3 lens_hash`
- **Covers**: `IDEA-0636`
- **Problem statement**: Multi-version P2P peers need reversible schema translation without forcing synchronized upgrades.
- **Acceptance criteria**:
  1. Implement Track G Level-1 bidirectional lens primitives (`rename`, `add`, `remove`, `hoist`, `plunge`, `wrap`, `convert`) addressed by `lens_hash` with round-trip property tests.

### Packet G2-C: Event-graph session headers/checkpoints (`#2240`) and full-fidelity knowledge export (`#6439`)

- **Proposed title**: `feat(id-store): add event-graph session headers/segment checkpoints (#2240) and full-fidelity graph export (#6439)`
- **Covers**: `IDEA-0242`, `IDEA-0234`
- **Problem statement**: Long event streams lack named session headers and segment checkpoints (`#2240`), and knowledge export must preserve full graph revisions, links, and provenance (`#6439`).
- **Acceptance criteria**:
  1. Add session-header/checkpoint event kinds and verify lossless round-trip export/import of revisions, links, and provenance.

### Packet G2-D: Explicit embedder compatibility boundary and reusable first-app slices (`#2031`/`#3788`)

- **Proposed title**: `feat(id-core): define explicit embedder compatibility boundary fixture and compose reusable #2031/#3788 first-app slices`
- **Covers**: `IDEA-0231`, `IDEA-0232`
- **Problem statement**: Embedders need a minimal compatibility fixture (headless authorized snapshot read + renderer consumer), and `#2031` needs clean composition of durable generic event bodies with `#3788`.
- **Acceptance criteria**:
  1. Ship the minimal embedder compatibility fixture in CI and verify reusable `#2031`/`#3788` slice composition.

### Packet G2-E: IRC-first chat ALPN and Roclet reactive notebooks as ID apps

- **Proposed title**: `feat(id-apps): build IRC-first graph-linked chat ALPN and Roclet reactive notebook ID app`
- **Covers**: `IDEA-0236`, `IDEA-0241`
- **Problem statement**: ID lacks a dedicated IRC-first chat ALPN backed by graph-linked channels/groups and a reactive notebook app (Roclet) recomputing derived cells with pinned guests and explicit effect grants.
- **Acceptance criteria**:
  1. Implement the IRC-first chat ALPN prototype and Roclet reactive notebook app with deterministic pinned-guest recomputation.

### Packet G2-F: Web asset embedding decision (`#6377`/`#6381`)

- **Proposed title**: `docs(adr,id-web): settle web/dist compile-time embedding decision (#6377) and wire #6381 Atlas file-tag views`
- **Covers**: `IDEA-0244`
- **Problem statement**: `#6377`/`#6381` need an explicit decision on compile-time `web/dist` embedding vs runtime loading before wiring Atlas-derived file-tag views.
- **Acceptance criteria**:
  1. Record the embedding ADR and wire `#6381` file-tag views accordingly.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0231` | 3 | **Clustered -> Packet G2-D** | Explicit embedder compatibility boundary with minimal headless graph-snapshot + renderer consumer fixture. |
     | `IDEA-0232` | 3 | **Clustered -> Packet G2-D** | First app (`#2031`) composing reusable slices (durable generic event bodies, did-it schema/evaluator `#3788`). |
     | `IDEA-0234` | 3 | **Clustered -> Packet G2-C** | Full-fidelity knowledge interchange and export carrying revisions, links, and provenance (`#6439`). |
     | `IDEA-0236` | 3 | **Clustered -> Packet G2-E** | IRC-first chat on ID (channels as graph-linked objects, signed 1:1 envelopes, dedicated chat ALPN). |
     | `IDEA-0241` | 3 | **Clustered -> Packet G2-E** | Roclet reactive notebooks as an ID app (authoritative source/attachments/dependency hashes + pinned guest recomputation). |
     | `IDEA-0242` | 3 | **Clustered -> Packet G2-C** | Session headers and segment checkpoints in the event graph (`#2240`). |
     | `IDEA-0243` | 3 | **Clustered -> Packet G2-A** | Versioned schema registry (`succeeds` edges for same-schema; signed provenance derivatives for cross-schema migration). |
     | `IDEA-0244` | 3 | **Clustered -> Packet G2-F** | Web asset embedding decision for `#6377`/`#6381` (compile-time `web/dist` vs runtime) + Atlas file-tag wiring. |
     | `IDEA-0569` | 2 | **Clustered -> Packet G2-A** | External typed object/entity/link creation pipeline with `AppendAdmission` schema validation and watcher fan-out. |
     | `IDEA-0636` | 2 | **Clustered -> Packet G2-B** | Content-addressed bidirectional schema lens runtime (Cambria lineage: rename/add/remove/hoist/plunge/wrap/convert, BLAKE3 `lens_hash`). |
