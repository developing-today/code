# Research-Inventory Triage — Authority & Trust Part 1: Trust Views, Admission, & Boards

- **Snapshot commit**: `84deec1545dadd99c6b1932c19aba97748c154fe`
- **Generated (UTC)**: `2026-12-09T20:25:03Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `authority-and-trust` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0005`, `IDEA-0006`, `IDEA-0008`, `IDEA-0093`, `IDEA-0094`, `IDEA-0100`, `IDEA-0101`, `IDEA-0104`, `IDEA-0117`, `IDEA-0618`).
- **Dedupe evidence**: Checked GitHub issues (`writer-set OR admission OR board OR memo-cache id`, `#10192`, `#20791`, `#17198`, `#2898`, `#5545`) and `pkgs/id/crates/id-events/src/admission.rs`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (2026-12-27, verified at `aa87628744`)**: Writer-set, admission, and board projection slices have landed since the `2026-12-09` snapshot (`84deec1545`):
>
> - **Packet `A1-A` (`IDEA-0005`, `IDEA-0008`, `IDEA-0117`)**: Signed `idset.writer`, `idset.rescind`, and `idset.view` canonical CBOR event kinds, set-algebra combinators, counted/uncounted view projection, and store wiring landed across `pkgs/id/crates/id-events/src/idset.rs` (1,408 lines, `#3854`), `pkgs/id/crates/id-events/src/idset/view.rs` (759 lines: `WriterSetOp`, `expand_set`, `count_set`, `evaluate_writer_set_candidates`), `pkgs/id/crates/id-events/src/idset/project.rs` (1,130 lines: pure `Projection` over `(C, S, F, R)`), and `pkgs/id/crates/id-events/src/event_store/writer_set.rs` (912 lines, `#6690`: `DiscoveredWriterSet`, `WriterSetStoreError`).
> - **Packet `A1-D` (`IDEA-0100`, `IDEA-0101`)**: Curated-board signed reversible intake queues and pure board-view forest projection landed in `pkgs/id/crates/id-core/src/graph/board_intake.rs` (604 lines, `#23192` / `IDEA-0366`: `IntakeDecision`, `IntakePolicy`, `IntakeQueue`), `pkgs/id/crates/id-core/src/graph/board_view.rs` (1,060 lines, `#13096`: `BoardThreadView`, `project_board`, `project_board_with_tombstones`), and `pkgs/id/crates/id-core/src/graph/view.rs` (464 lines, `#10235`: `GraphView`).
> - **`IDEA-0104` (admission)**: Retained-event admission in `pkgs/id/crates/id-events/src/admission.rs` (709 lines, `#10192`: `EventsAdmission`, `BatchAdmissionItem`, `EventsAdmissionOutcome`) is joined by append-list admission in `pkgs/id/crates/id-events/src/graph_admission.rs` (218 lines, `#10237`: `AdmissionPolicy`, `AppendAdmission`).
> - **Still open**: Packet `A1-B` (`IDEA-0006`, `IDEA-0618` zero-trust shared memo cache verification postures), Packet `A1-C` (`IDEA-0093`, `IDEA-0094` searchable-corpus three-proposition boundary and Alice/Bea/Cy proof fixture), and portable themes / playable posts for `A1-D`.

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                                                     | Target Packet / Existing Issue / Reason                                                                                                                  |
| ----------- | ---- | --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0005` | 1    | **Clustered -> Packet A1-A**                                    | Accept-all ingest with writer-set views as the trust model (visibility as projection over writer sets).                                                  |
| `IDEA-0006` | 1    | **Clustered -> Packet A1-B**                                    | Reconstruction is admission: admit objects/programs only by reconstructing and verifying them (`#2898`).                                                 |
| `IDEA-0008` | 1    | **Clustered -> Packet A1-A**                                    | Writer sets v2: view-as-object, set algebra, federation and discovery v2 over v1 projection (`#5545`).                                                   |
| `IDEA-0093` | 3    | **Clustered -> Packet A1-C**                                    | Define reader searchable corpus separating authorized object, authorized edge, and hosted-model text permission.                                         |
| `IDEA-0094` | 3    | **Clustered -> Packet A1-C**                                    | End-to-end Alice/Bea/Cy board-post proof fixture across publish, merge, revocation, lost-reply, and search rebuild.                                      |
| `IDEA-0100` | 3    | **Clustered -> Packet A1-D**                                    | ID boards v1: signed board objects, portable themes, playable posts, and moderation as three trust views.                                                |
| `IDEA-0101` | 3    | **Clustered -> Packet A1-D**                                    | ID boards architectural model: graph objects with Iroh identity, shareable themes, federation, accept-all/trust-filter.                                  |
| `IDEA-0104` | 3    | **Superseded / largely landed (`#10192`, audited in `#20791`)** | `LocalEvents`, `BridgeBatchAdmission`, and `SyncAdmission` landed under `#10192`; remaining direct callers audited in `20791-b1`.                        |
| `IDEA-0117` | 3    | **Clustered -> Packet A1-A**                                    | Writer-set objects as signed event kinds versioned by owner chain sequence with view projection and discovery query.                                     |
| `IDEA-0618` | 3    | **Clustered -> Packet A1-B**                                    | Zero-trust shared memo cache verification (B19/Ed25519 receipts, `AlwaysReconstruct`, `TrustedBuilderWithSpotCheck`, `QuorumKofN`, B18 probe isolation). |

## 2. Issue-Ready Packets

### Packet A1-A: Signed writer-set event kinds, view-as-object projection, and set algebra

- **Proposed title**: `feat(id-core,id-sync): implement signed writer-set event kinds, view-as-object projection, and set algebra`
- **Covers**: `IDEA-0005`, `IDEA-0008`, `IDEA-0117`
- **Problem statement**: The trust model separates accept-all ingest from visibility projection over writer sets, but writer sets are not yet first-class signed event kinds versioned by owner chain sequence with composable view-as-object set algebra (union, intersection, exclusion) and discovery queries.
- **Dedupe evidence**: Checked `#5545` and open issues for writer-set views; no open implementation issue owns signed writer-set event kinds + v2 set algebra.
- **Acceptance sketch**:
  1. Define signed writer-set event kind versioned by owner chain sequence.
  2. Implement view-as-object projection and set-algebra combinators over accept-all storage with deterministic unit tests.

### Packet A1-B: Reconstruction-as-admission and zero-trust shared memo cache verification

- **Proposed title**: `feat(id-core,id-store): enforce reconstruction-as-admission and zero-trust shared memo cache verification with B18 probe isolation`
- **Covers**: `IDEA-0006`, `IDEA-0618`
- **Problem statement**: Nodes must admit objects and programs by reconstructing and verifying them rather than trusting delivering peers, and shared hub/P2P `iroh-blobs` memo caches need signed B19/Ed25519 execution receipts, configurable verification postures (`AlwaysReconstruct`, `TrustedBuilderWithSpotCheck` with B02/B28 quarantine, `QuorumKofN`), and tenant/scope key partitioning against hash-membership existence probes.
- **Dedupe evidence**: Checked `#2898` and Track G memo-cache issues; no open issue covers shared memo cache verification postures and B18 probe isolation.
- **Acceptance sketch**:
  1. Bind shared memo entries to signed execution receipts and implement `AlwaysReconstruct`, `TrustedBuilderWithSpotCheck`, and `QuorumKofN` verifiers.
  2. Partition memo lookup keys by tenant/scope and add negative tests proving cross-tenant existence probes fail.

### Packet A1-C: Searchable-corpus authorization boundary and end-to-end board-post proof fixture

- **Proposed title**: `design(id): define reader searchable-corpus authorization boundary and end-to-end Alice/Bea/Cy board-post proof fixture`
- **Covers**: `IDEA-0093`, `IDEA-0094`
- **Problem statement**: Search indexing and hosted-model requests currently blur three distinct authorization propositions (authorized object, authorized edge, and hosted-model text permission), and no single cross-node proof fixture validates publish, offline merge, revocation, lost-reply effect, and search rebuild end-to-end.
- **Dedupe evidence**: Checked open issues for searchable corpus and board-post proof; none filed.
- **Acceptance sketch**:
  1. Document and enforce the three-proposition searchable-corpus boundary in search/index queries.
  2. Add the Alice/Bea/Cy board-post integration fixture exercising local + hosted sync, revocation, and search rebuild.

### Packet A1-D: ID boards v1 (signed boards, portable themes, playable posts, trust-view moderation)

- **Proposed title**: `feat(id): build ID boards v1 with signed board objects, portable themes, playable posts, and trust-view moderation`
- **Covers**: `IDEA-0100`, `IDEA-0101`
- **Problem statement**: ID boards (a modern phpBB on graph objects and Iroh identity) needs a concrete v1 slice combining signed board objects, portable shareable themes, playable posts, cross-server federation, and moderation expressed as the three trust views.
- **Dedupe evidence**: Checked open issues for boards v1 (`#2054` design doc referenced, no active v1 implementation issue).
- **Acceptance sketch**:
  1. Define signed board/thread/post schemas and portable theme package format.
  2. Wire the three trust-view filters and cross-server board sync fixture.
