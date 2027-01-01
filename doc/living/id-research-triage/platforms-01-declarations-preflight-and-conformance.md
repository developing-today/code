# Research-Inventory Triage — Platforms & Clients: Declarations, Pre-Flight, & Conformance

- **Snapshot commit**: `6eab8fe82a7d5d9487fffc7065b8a9d5181254ee`
- **Generated (UTC)**: `2026-12-10T00:16:04Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: All 7 un-issued `platforms` entries + 1 `clients` entry from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0479`, `IDEA-0524`, `IDEA-0525`, `IDEA-0526`, `IDEA-0527`, `IDEA-0528`, `IDEA-0529`, `IDEA-0652`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21541`, `#21549`, `#13623`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (`2026-12-30`, re-verified at `acb754ef71`)**: Core `id-caps` implementations and integration tests for the entries triaged above have landed:
>
> - **`IDEA-0479` (`landed`, `#18843`), `IDEA-0524`, `IDEA-0525` (issue links backfilled in code)**: Landed in `pkgs/id/crates/id-caps/src/world_facts.rs` (793 lines; `WorldFacts`, `PersistencePolicy`, `WorldFactsRefusal`, `#18843` step 2), `pkgs/id/crates/id-caps/src/platform_declaration.rs` (627 lines; `PlatformDeclaration`, `PlatformRefusal`, `validate_platform_declaration`, `#18876`), and `pkgs/id/crates/id-caps/src/preflight.rs` (1,767 lines; `DeclaredSide`, `ScannedSide`, `OfferedSide`, `DisagreementKind`, `#18877`).
> - **`IDEA-0526` (Packet P1-A, `partially-landed`)**: Platform operand and optional specialization degradation landed in `pkgs/id/crates/id-caps/src/platform_operand.rs` (345 lines; `Fallback`, `OptionalSpecialization`, `Absence`, `Degraded`, `RequiredAbsent`, `PlatformComposition`, `evaluate_on_platform`, `#22891`) with contract tests in `pkgs/id/crates/id-caps/tests/wants_protocol_platform_operand_contract.rs`.
> - **`IDEA-0528` (Packet P1-B)**: Signed ECS workload performance evidence and deterministic fixture sampling landed in `pkgs/id/crates/id-caps/src/platform_performance.rs` (844 lines; `PlatformPerformanceEvidence`, `SignedPlatformPerformanceEvidence`, `classify_performance_evidence`, `assess_update_budget`) and `pkgs/id/crates/id-caps/src/platform_performance_fixture.rs` (441 lines; `EcsWorkloadFixture`, `GuestRuntimeProfile`, `HostProfile`, `measure_signed_evidence`).
> - **`IDEA-0529` (Packet P1-C, `partially-landed`)**: Conformance kit corpus and runner live in `pkgs/id/crates/id-caps/src/conformance_kit.rs` (1,252 lines; `ConformanceSuite`, `ConformanceCaseResult`, `ConformanceReport`, `passes_exact_cases`, `run_core_conformance_kit`), backed by the integration and property-test suite in `pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs` (1,902 lines; previously noted as missing on `2026-12-27`).
> - **`IDEA-0652` (Packet P1-D, `partially-landed`)**: Epoch-to-epoch specialization parity-drift detection landed in `pkgs/id/crates/id-caps/src/specialization.rs` (2,047 lines; `PlatformParitySnapshot`, `ParityDriftSeverity`, `ParityDriftFinding`, `ParityDriftReport`, `detect_parity_drift`, `detect_upgrade_parity_drift`) and `pkgs/id/crates/id-caps/src/session_synth/synth.rs` (1,248 lines; `capture_parity_snapshot_with_aliases`).

## 1. Entry Accounting Table (8 Entries)

| Entry ID    | Tier | Disposition                                           | Target Packet / Existing Issue / Reason                                                                                                      |
| ----------- | ---- | ----------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0479` | 2    | **Flagged: `status=open-issue` (backfill TOML link)** | Pre-join world facts (`clients`) is already marked `status = "open-issue"` without an `issue` number; backfill TOML.                         |
| `IDEA-0524` | 1    | **Flagged: `status=open-issue` (backfill TOML link)** | Platform declaration artefact is already marked `status = "open-issue"` without an `issue` number; backfill TOML.                            |
| `IDEA-0525` | 1    | **Flagged: `status=open-issue` (backfill TOML link)** | Three-way pre-flight checker (declared vs scanned vs offered) is marked `status = "open-issue"` without an `issue` number; backfill TOML.    |
| `IDEA-0526` | 2    | **Clustered -> Packet P1-A**                          | Declared optional specializations in the embed/integrate composition algebra with graceful degradation when absent.                          |
| `IDEA-0527` | 2    | **Deduped -> open `#21541`**                          | Kitty + companion-process template declaration (`#13623`) is covered by `#21541` (Kitty fast-path extensions + `id-companion/1` protocol).   |
| `IDEA-0528` | 3    | **Clustered -> Packet P1-B**                          | ECS workload performance classes in platform declarations (iteration/query cost shape + scanned component-access sets).                      |
| `IDEA-0529` | 2    | **Clustered -> Packet P1-C**                          | Platform conformance kit fixture corpus (`partially-landed` in `id-caps/src/conformance_kit.rs`) with self-certification result publication. |
| `IDEA-0652` | 3    | **Clustered -> Packet P1-D**                          | Specialization parity-drift detector across sequential `PlatformDeclaration` epochs (`partially-landed` in `id-caps`).                       |

## 2. Issue-Ready Packets

### Packet P1-A: Declared optional specializations in the composition algebra

- **Proposed title**: `feat(id-caps): add platform operand and optional specialization degradation to embed/integrate composition algebra`
- **Covers**: `IDEA-0526`
- **Problem statement**: Apps integrating optional platform accelerators, canvases, or stills pipelines lack a formal composition-algebra operand to degrade cleanly to un-specialized paths without forking per platform.
- **Sources**: `pkgs/id/book/research/research-platforms.md (Track D, 2026-12-03)`
- **Acceptance criteria**:
  1. Extend `composition_purity.rs` with a platform operand for optional specializations and verify deterministic degradation when a platform omits the component.

### Packet P1-B: ECS workload performance classes in platform declarations

- **Proposed title**: `feat(id-caps,id-worlds): declare ECS workload performance classes in PlatformDeclaration and scan component-access sets`
- **Covers**: `IDEA-0528`
- **Problem statement**: Pre-flight currently cannot distinguish "an ECS swarm/game app runs" from "runs at frame rate" because platform declarations omit entity-component iteration and query cost shapes.
- **Sources**: `pkgs/id/book/research/research-platforms.md (Track D, 2026-12-03)`
- **Acceptance criteria**:
  1. Add ECS workload performance-class fields to platform declarations and wire scanned component-access sets into pre-flight diagnostics.

### Packet P1-C: Platform conformance kit fixture corpus and self-certification publication

- **Proposed title**: `feat(id-caps): complete platform conformance kit fixture corpus and self-certification report format`
- **Covers**: `IDEA-0529`
- **Problem statement**: `id-caps/src/conformance_kit.rs` is partially landed, but third-party platforms and fantasy consoles still need the full `(app declaration + scan, platform declaration)` corpus and published self-certification report alongside declarations.
- **Sources**: `pkgs/id/book/research/research-platforms.md (Track D, 2026-12-03)`, `pkgs/id/crates/id-caps/src/conformance_kit.rs`
- **Acceptance criteria**:
  1. Expand `platform_conformance_kit.rs` to cover all exact pre-flight outcomes (including named missing capabilities) and define the signed self-certification result artifact.

### Packet P1-D: Specialization parity-drift detector across shell and platform upgrades

- **Proposed title**: `feat(id-caps): detect SpecializationManifest parity drift across sequential PlatformDeclaration epochs`
- **Covers**: `IDEA-0652`
- **Problem statement**: When a shell or platform upgrades across `PlatformDeclaration` epochs, worlds with pinned specializations lack automated parity-drift warnings when required capabilities disappear or divergence severity changes.
- **Sources**: `pkgs/id/book/research/research-reflection-memo.md`, `pkgs/id/crates/id-caps/src/specialization.rs`
- **Acceptance criteria**:
  1. Implement epoch-to-epoch comparison of pinned `SpecializationManifest` digests and `SpecializationPreflight` parity cards, surfacing explicit warnings on capability loss or behavior drift.

## 3. Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Fields contract L54–L65 per `#4988`; Surface 4 GitHub Actions schedules L732–L840 verified 94/94 against `.github/workflows/*.yml`).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`), [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`, cron `41 8 * * *`, `workflow_dispatch`), [`.github/workflows/id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, cron `17 7 * * *`, `workflow_dispatch`).
