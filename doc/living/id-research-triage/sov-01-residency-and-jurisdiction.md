# Research-Inventory Triage — Sovereignty: Residency & Jurisdiction (9 Entries)

- **Snapshot commit**: `3596b36745afc661cf0b488ede2f73bf0546997c`
- **Generated (UTC)**: `2026-12-09T19:58:24Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: All 9 un-issued `sovereignty` entries in `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0020`, `IDEA-0050`, `IDEA-0415`, `IDEA-0416`, `IDEA-0417`, `IDEA-0418`, `IDEA-0419`, `IDEA-0420`, `IDEA-0421`).
- **Dedupe evidence**: Checked GitHub issues (`identity OR residency OR sovereignty id`, open `#20627`, `#15538`, `#3898`), `pkgs/id/src/hosted_migration.rs`, `hosted_transfer.rs`, `hosted_freeze.rs`, `hosted_world_partition.rs`, `pkgs/id/crates/id-events/src/residency_routes.rs`, `residency_sync.rs`, and `pkgs/id/hosted-worker/src/migration-*.ts`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (9 Entries)

| Entry ID    | Tier | Disposition                                    | Target Packet / Existing Issue / Landed Code                                                                                                                                                                                         |
| ----------- | ---- | ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `IDEA-0020` | 1    | **Clustered -> Packet S1-A**                   | Residency framework (declarations, evidence, enforcement, `#5683`) — pure evaluator exists in `id-events/src/residency_routes.rs` & `residency_sync.rs`, but live route enforcement (`IDEA-0421`) is not wired yet.                  |
| `IDEA-0050` | 2    | **Superseded (largely landed) -> Packet S1-B** | Epoch-fenced migration, freeze, and resumable transfer are checked in (`src/hosted_migration.rs`, `hosted_freeze.rs`, `hosted_transfer.rs`, `hosted-worker/src/migration-*.ts`); remaining live deployment canary is in Packet S1-B. |
| `IDEA-0415` | 3    | **Clustered -> Packet S1-B**                   | Durable Object jurisdiction pinning for per-user hosted stores (explicitly distinguishing `jurisdiction` from latency-only `locationHint`).                                                                                          |
| `IDEA-0416` | 3    | **Clustered -> Packet S1-B**                   | Hosted deployment gates & real-account jurisdiction canary (blocked on `#2285` and `#3403`).                                                                                                                                         |
| `IDEA-0417` | 3    | **Flagged: product decision (open question)**  | "Whether the hosted offer asks for a jurisdiction at signup, or assigns one jurisdiction for everyone" is a product/business decision for Drew, not an engineering implementation issue until decided.                               |
| `IDEA-0418` | 3    | **Superseded (largely landed) -> Packet S1-B** | Jurisdiction-aware tenant stores & migration protocol are checked in (`hosted-worker/src/migration-operator.ts`, `migration-fence.ts`, `migration-snapshot.ts`); single-account canary/runbook validation belongs in Packet S1-B.    |
| `IDEA-0419` | 3    | **Superseded by `IDEA-0420`**                  | Exploratory open question ("Shared-world residency across jurisdictions") was resolved in favor of partitioning (`IDEA-0420` + `src/hosted_world_partition.rs`).                                                                     |
| `IDEA-0420` | 3    | **Clustered -> Packet S1-C**                   | Shared-world jurisdiction partitioning (partition, not cross-jurisdiction membership, with privacy-policy & launch gates; builds on `src/hosted_world_partition.rs` and `#3898`).                                                    |
| `IDEA-0421` | 3    | **Clustered -> Packet S1-A**                   | Wire the pure residency evaluator into `send`, `accept`, `persist`, `queue`, `execute`, and `retry` routes.                                                                                                                          |

## 2. Issue-Ready Packets

### Packet S1-A: Wire pure residency evaluator into all live send/accept/persist/queue/execute/retry routes

- **Proposed title**: `impl(id): wire residency evaluator into live send, accept, persist, queue, execute, and retry routes (#5683)`
- **Covers**: `IDEA-0020`, `IDEA-0421`
- **Problem statement**: The residency evaluator (`crates/id-events/src/residency_routes.rs`, `residency_sync.rs`) is currently pure and changes no production route behavior. Wiring `evaluate` into `send`, `accept`, `persist`, `queue`, `execute`, and `retry` turns residency declarations and evidence into live enforcement.
- **Dedupe evidence**: Checked open issues for `identity OR residency OR sovereignty`; no open issue wires the residency evaluator across the six live mutation/routing boundaries.
- **Acceptance sketch**:
  1. Call the residency evaluator before `send`, `accept`, `persist`, `queue`, `execute`, and `retry` with fail-closed refusal on policy violation.
  2. Add bypass tests verifying disallowed cross-jurisdiction transfers/writes are refused before side effects.

### Packet S1-B: Durable Object jurisdiction pinning and real-account hosted jurisdiction canary

- **Proposed title**: `ops(id-hosted): enforce Durable Object jurisdiction pinning and run real-account jurisdiction canary (#2285, #3403)`
- **Covers**: `IDEA-0415`, `IDEA-0416` (plus operational verification of `IDEA-0050`, `IDEA-0418`)
- **Problem statement**: While epoch-fenced migration primitives (`migration-fence.ts`, `migration-operator.ts`, `hosted_migration.rs`) are checked in, production Durable Object jurisdiction pinning (never confusing `locationHint` for a residency guarantee) and the real-account jurisdiction canary remain gated on `#2285` and `#3403`.
- **Dedupe evidence**: `#15538` covers per-tenant D1 rehoming and `#20627` covers live world migration between hosts; neither owns DO jurisdiction pinning verification or the hosted jurisdiction canary gate.
- **Acceptance sketch**:
  1. Audit all DO stub creation sites in `hosted-worker/src/` to ensure explicit `jurisdiction` pinning is used where residency is declared.
  2. Execute and document the single-account jurisdiction canary runbook once `#2285` and `#3403` clear.

### Packet S1-C: Enforce shared-world jurisdiction partitioning and launch gates

- **Proposed title**: `impl(id-worlds): enforce shared-world jurisdiction partitioning and non-cross-jurisdiction membership gates`
- **Covers**: `IDEA-0420` (resolving `IDEA-0419`)
- **Problem statement**: Shared worlds with multi-jurisdiction participants must be partitioned by jurisdiction rather than mixing cross-jurisdiction membership, building on `src/hosted_world_partition.rs` and `#3898`.
- **Dedupe evidence**: `#3898` covers partition-scoped world routing/admission; this packet owns the residency-partition enforcement tests and launch-gate checklist.
- **Acceptance sketch**:
  1. Refuse cross-jurisdiction world membership joins when partition residency rules apply.
  2. Add integration tests verifying partition isolation and honest privacy-policy/refusal diagnostics.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Landed Code |
     | --- | --- | --- | --- |
     | `IDEA-0020` | 1 | **Clustered -> Packet S1-A** | Residency framework (declarations, evidence, enforcement, `#5683`) — pure evaluator exists in `id-events/src/residency_routes.rs` & `residency_sync.rs`, but live route enforcement (`IDEA-0421`) is not wired yet. |
     | `IDEA-0050` | 2 | **Superseded (largely landed) -> Packet S1-B** | Epoch-fenced migration, freeze, and resumable transfer are checked in (`src/hosted_migration.rs`, `hosted_freeze.rs`, `hosted_transfer.rs`, `hosted-worker/src/migration-*.ts`); remaining live deployment canary is in Packet S1-B. |
     | `IDEA-0415` | 3 | **Clustered -> Packet S1-B** | Durable Object jurisdiction pinning for per-user hosted stores (explicitly distinguishing `jurisdiction` from latency-only `locationHint`). |
     | `IDEA-0416` | 3 | **Clustered -> Packet S1-B** | Hosted deployment gates & real-account jurisdiction canary (blocked on `#2285` and `#3403`). |
     | `IDEA-0417` | 3 | **Flagged: product decision (open question)** | "Whether the hosted offer asks for a jurisdiction at signup, or assigns one jurisdiction for everyone" is a product/business decision for Drew, not an engineering implementation issue until decided. |
     | `IDEA-0418` | 3 | **Superseded (largely landed) -> Packet S1-B** | Jurisdiction-aware tenant stores & migration protocol are checked in (`hosted-worker/src/migration-operator.ts`, `migration-fence.ts`, `migration-snapshot.ts`); single-account canary/runbook validation belongs in Packet S1-B. |
     | `IDEA-0419` | 3 | **Superseded by `IDEA-0420`** | Exploratory open question ("Shared-world residency across jurisdictions") was resolved in favor of partitioning (`IDEA-0420` + `src/hosted_world_partition.rs`). |
     | `IDEA-0420` | 3 | **Clustered -> Packet S1-C** | Shared-world jurisdiction partitioning (partition, not cross-jurisdiction membership, with privacy-policy & launch gates; builds on `src/hosted_world_partition.rs` and `#3898`). |
     | `IDEA-0421` | 3 | **Clustered -> Packet S1-A** | Wire the pure residency evaluator into `send`, `accept`, `persist`, `queue`, `execute`, and `retry` routes. |
