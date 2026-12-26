# Research-Inventory Triage — Operations Part 1: `id-netsim`, Multi-TB DR, Observability, & Releases

- **Snapshot commit**: `d1e7f23763b0c44ba2925e671ee868f507f3840c`
- **Generated (UTC)**: `2026-12-09T21:49:10Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 12 un-issued `operations` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0054`, `IDEA-0055`, `IDEA-0426`, `IDEA-0428`, `IDEA-0429`, `IDEA-0431`, `IDEA-0432`, `IDEA-0551`, `IDEA-0634`, `IDEA-0635`, `IDEA-0648`, `IDEA-0649`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21492`, `#21527`, `#21542`, `#18847`, `#13744`, `#7572`, `#5685`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (12 Entries)

| Entry ID    | Tier | Disposition                                              | Target Packet / Existing Issue / Reason                                                                                                                                                                            |
| ----------- | ---- | -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `IDEA-0054` | 2    | **Deduped / partially covered (`#21527` + `id-groups`)** | Group key agreement (BeeKEM / p2panda-encryption DCGKA rotation) and signed revocable grants are covered by `#21527` and `id-groups/src/encryption/`; external pre-release cryptography audit remains an ops gate. |
| `IDEA-0055` | 2    | **Clustered -> Packet O1-D**                             | `#5685` tiered CI benchmark & adversarial DoS programme (`#5891` generator, `#5892` DoS catalogue, `#5893` CI tiering, `#5894` baseline, `#5897` regression gates).                                                |
| `IDEA-0426` | 3    | **Clustered -> Packet O1-E**                             | Versioned release workflow, tag-and-publish changelog gate, and binary self-update mechanism.                                                                                                                      |
| `IDEA-0428` | 3    | **Clustered -> Packet O1-E**                             | Book custom domain wiring (hostname, DNS records, GitHub Pages custom domain).                                                                                                                                     |
| `IDEA-0429` | 3    | **Flagged: milestone tracking item**                     | "Close Phase 12 and tag the first release" — roadmap tracking checklist rather than a single engineering issue (depends on Packet O1-E).                                                                           |
| `IDEA-0431` | 3    | **Clustered -> Packet O1-E**                             | Daemon mode, systemd/NixOS service units, and `stop` verb for `id serve`.                                                                                                                                          |
| `IDEA-0432` | 3    | **Clustered -> Packet O1-E**                             | Per-product platform release tag grammar (`id-<product>-<platform>-v<version>`) and signed release manifest.                                                                                                       |
| `IDEA-0551` | 3    | **Deduped -> open `#21492`**                             | PARC Smalltalk/Masterscope live read-only world, graph, and capability cross-reference inspector is verbatim `#21492`.                                                                                             |
| `IDEA-0634` | 2    | **Clustered -> Packet O1-A**                             | Unified cross-platform app test harness (`id world test-matrix`) sweeping declared platforms and required/optional/any-of/revoked capability matrices.                                                             |
| `IDEA-0635` | 2    | **Clustered -> Packet O1-A**                             | Deterministic multiplayer network and storage simulator (`pkgs/id/crates/id-netsim/`, FoundationDB/Turmoil lineage) for latency, partitions, torn writes, and Byzantine frames in CI.                              |
| `IDEA-0648` | 2    | **Clustered -> Packet O1-B**                             | Multi-TB hub disaster recovery: store-specific PITR (Litestream/Postgres/Redpanda), live non-blocking `host_drill.rs` drills, and monotonic `lease_epoch` split-brain fencing (`#7572`).                           |
| `IDEA-0649` | 2    | **Clustered -> Packet O1-C**                             | Privacy-preserving `OwnerReport` v2 author observability (platform mix, capability pre-flight shortfall histograms, 6-vector `QuotaCap` attribution, k-anonymity, OTLP, optional IETF PPM DAP/Prio3).              |

## 2. Issue-Ready Packets

### Packet O1-A: Deterministic simulator (`id-netsim`) and cross-platform `id world test-matrix` runner

- **Proposed title**: `feat(id-netsim,id-cli): build deterministic network/storage simulator (id-netsim) and cross-platform id world test-matrix harness`
- **Covers**: `IDEA-0635`, `IDEA-0634`
- **Problem statement**: Distributed sync/storage bugs (asymmetric partitions, clock skew, torn writes, swizzle-clogging, forged journal frames) require a single-threaded seeded discrete-event simulator (`pkgs/id/crates/id-netsim/`), and multi-platform Roc apps need `id world test-matrix` to replay one declarative transcript across `roc-world`, `roc-web-wasm`, `roc-html`, `roc-gemini`, `roc-gopher`, and `roc-stdio` while sweeping capability shortfalls and mid-session revocations.
- **Dedupe evidence**: Checked open issues (`#21542` covers live multi-bot ECS harness, not deterministic seeded `id-netsim` fault injection or `id world test-matrix`).
- **Acceptance sketch**:
  1. Create `pkgs/id/crates/id-netsim/` with seeded virtual network/storage fault injection (partitions, jitter, clock skew, torn writes, Byzantine frames).
  2. Implement `id world test-matrix` sweeping all declared platforms and capability-shortfall/revocation states in CI.

### Packet O1-B: Multi-TB hub disaster recovery (store-specific PITR, live restore drills, `lease_epoch` split-brain fencing)

- **Proposed title**: `feat(id-worlds): implement multi-TB hub DR (store-specific PITR, non-blocking live restore drills, monotonic lease_epoch fencing)`
- **Covers**: `IDEA-0648`
- **Problem statement**: Production hubs need store-specific PITR (Litestream with logical-digest verification, Postgres WAL, Redpanda tiered storage), non-blocking live-world snapshot drills in `host_drill.rs` (`#13744`), and monotonic `lease_epoch` storage fencing preventing split-brain during Spill v2 failover (`#7572`).
- **Dedupe evidence**: `#21512` covers Litestream/S3 adapters; non-blocking live-world DR drills and monotonic `lease_epoch` split-brain fencing (`#7572`) remain un-issued.
- **Acceptance sketch**:
  1. Upgrade `host_drill.rs` to run non-blocking live-world snapshot restore drills with digest verification.
  2. Enforce monotonic `lease_epoch` fencing on failover with split-brain fault tests.

### Packet O1-C: Privacy-preserving `OwnerReport` v2 author observability

- **Proposed title**: `feat(id-worlds): extend OwnerReport v2 with privacy-gated platform mix, capability shortfall histograms, 6-vector QuotaCap, and OTLP/DAP export`
- **Covers**: `IDEA-0649`
- **Problem statement**: `world_owner_report.rs` lacks privacy-preserving aggregates for concurrent platform/tier mix, capability pre-flight shortfall histograms, specialization usage, 6-vector `QuotaCap` cost attribution, k-anonymity cell suppression, low-cardinality OTLP export, and optional IETF PPM DAP/Prio3 aggregation.
- **Dedupe evidence**: Checked open observability issues; no open issue covers `OwnerReport` v2.
- **Acceptance sketch**:
  1. Extend `world_owner_report.rs` with k-anonymity-suppressed histograms, 6-vector `QuotaCap` attribution, and low-cardinality OTLP export.
  2. Add privacy-gate tests proving individual user events cannot be reconstructed from emitted reports.

### Packet O1-D: Tiered `#5685` benchmark & adversarial DoS CI gating

- **Proposed title**: `ci(id): promote #5685 workload generator (#5891), DoS scenario catalogue (#5892), and regression gates (#5897) to tiered blocking CI`
- **Covers**: `IDEA-0055`
- **Problem statement**: Today the benchmark workflow is non-blocking and the adversarial suite is a single in-process test file; `#5685` requires a shared workload generator (`#5891`), DoS scenario catalogue (`#5892`), CI tiering (`#5893`), standard baseline (`#5894`), and regression gates (`#5897`).
- **Dedupe evidence**: `#18847` tracks the six-cliff load-test programme; promoting `#5685` into tiered blocking CI gates remains un-issued.
- **Acceptance sketch**:
  1. Wire tiered CI workflows executing the shared generator, DoS catalogue, and baseline regression gates.

### Packet O1-E: Versioned release pipeline, tag grammar, `id serve` daemon/systemd units, and book custom domain

- **Proposed title**: `ops(id): add versioned release tag/manifest workflow (id-<product>-<platform>-v<version>), id serve daemon/systemd units, and book custom domain`
- **Covers**: `IDEA-0426`, `IDEA-0432`, `IDEA-0431`, `IDEA-0428`
- **Problem statement**: ID lacks a versioned release/changelog workflow with `id-<product>-<platform>-v<version>` signed manifests and self-update, `id serve` runs foreground-only without daemon/systemd units or a `stop` verb, and the book Pages site lacks custom domain DNS wiring.
- **Dedupe evidence**: Checked open ops/release issues; none own the release tag grammar, `id serve` service units, or book custom domain.
- **Acceptance sketch**:
  1. Add release workflow emitting signed `id-<product>-<platform>-v<version>` manifests and ship NixOS/systemd service units + `id serve stop`.
  2. Wire the chosen custom domain and DNS records for the published ID book.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0054` | 2 | **Deduped / partially covered (`#21527` + `id-groups`)** | Group key agreement (BeeKEM / p2panda-encryption DCGKA rotation) and signed revocable grants are covered by `#21527` and `id-groups/src/encryption/`; external pre-release cryptography audit remains an ops gate. |
     | `IDEA-0055` | 2 | **Clustered -> Packet O1-D** | `#5685` tiered CI benchmark & adversarial DoS programme (`#5891` generator, `#5892` DoS catalogue, `#5893` CI tiering, `#5894` baseline, `#5897` regression gates). |
     | `IDEA-0426` | 3 | **Clustered -> Packet O1-E** | Versioned release workflow, tag-and-publish changelog gate, and binary self-update mechanism. |
     | `IDEA-0428` | 3 | **Clustered -> Packet O1-E** | Book custom domain wiring (hostname, DNS records, GitHub Pages custom domain). |
     | `IDEA-0429` | 3 | **Flagged: milestone tracking item** | "Close Phase 12 and tag the first release" — roadmap tracking checklist rather than a single engineering issue (depends on Packet O1-E). |
     | `IDEA-0431` | 3 | **Clustered -> Packet O1-E** | Daemon mode, systemd/NixOS service units, and `stop` verb for `id serve`. |
     | `IDEA-0432` | 3 | **Clustered -> Packet O1-E** | Per-product platform release tag grammar (`id-<product>-<platform>-v<version>`) and signed release manifest. |
     | `IDEA-0551` | 3 | **Deduped -> open `#21492`** | PARC Smalltalk/Masterscope live read-only world, graph, and capability cross-reference inspector is verbatim `#21492`. |
     | `IDEA-0634` | 2 | **Clustered -> Packet O1-A** | Unified cross-platform app test harness (`id world test-matrix`) sweeping declared platforms and required/optional/any-of/revoked capability matrices. |
     | `IDEA-0635` | 2 | **Clustered -> Packet O1-A** | Deterministic multiplayer network and storage simulator (`pkgs/id/crates/id-netsim/`, FoundationDB/Turmoil lineage) for latency, partitions, torn writes, and Byzantine frames in CI. |
     | `IDEA-0648` | 2 | **Clustered -> Packet O1-B** | Multi-TB hub disaster recovery: store-specific PITR (Litestream/Postgres/Redpanda), live non-blocking `host_drill.rs` drills, and monotonic `lease_epoch` split-brain fencing (`#7572`). |
     | `IDEA-0649` | 2 | **Clustered -> Packet O1-C** | Privacy-preserving `OwnerReport` v2 author observability (platform mix, capability pre-flight shortfall histograms, 6-vector `QuotaCap` attribution, k-anonymity, OTLP, optional IETF PPM DAP/Prio3). |
