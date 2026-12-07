# Routine-user reflection memo: 3 months, 1 year, 2 years, and 5 years

_Living reflection record for the ID research and build programme ([#18437](https://github.com/developing-today/code/issues/18437), `PROMPT.md` §0, §Track H, and §Phase 4). First published 2026-12-06 alongside the dated immutable report `doc/2026-12-06T12-55-00Z_report_id-phase4-reflection-memo/README.md` after landing the Phase 4 foundational Rust contracts (`id-caps`, `id-core`, `id-store`) and book/demo sync. Companion to [The ID idea inventory: every recorded idea, its dependencies, and the priority order](research-idea-inventory.md) and [Scale, hosting shapes, and the long horizon](research-scale-hosting.md)._

_Created: 2026-12-06 · Last-modified: 2026-12-06 · Revision: 1_

## Why this chapter exists

The commissioning prompt sets a standing discipline for every completed concept: stop and ask what a routine user — not an implementer — will expect after **3 months**, **1 year**, **2 years**, and **5 years**, then fold concrete, non-duplicate follow-ups back into [`idea-inventory.toml`](idea-inventory.toml) and re-derive the priority order. Track H's [Scale, hosting shapes, and the long horizon](research-scale-hosting.md) established the practice; this living chapter records each execution pass's concrete reflection and links it to the dated report and the updated DAG.

**Epistemic rule:** Every code claim below cites exact landed modules, symbols, and verified tests. Every forecast about routine-user expectations and failure modes at 3 months, 1 year, 2 years, and 5 years is **explicitly marked as speculation** (design projection, not production telemetry).

## Pass 1 (2026-12-06): Phase 4 foundational contracts

### What actually landed in this pass

Five foundational contract slices landed as pure Rust library and `redb` store modules — without claiming runtime host or wire integration that has not shipped yet:

1. **Capability-requirement expressions (`IDEA-0446`, `IDEA-0534`, Phase 4 `#18437`):** `pkgs/id/crates/id-caps/src/cap_expr.rs` (`CapExpr`, `OptionalClause`, `CapRequirementsDoc`, `CapOfferSet`, `evaluate_requirements`) and `preflight_with_expr` in `pkgs/id/crates/id-caps/src/preflight.rs`.
2. **Specialization manifests & parity evaluation (`IDEA-0447`, `IDEA-0533`, Phase 4 `#18437`):** `pkgs/id/crates/id-caps/src/specialization.rs` (`SpecializationManifest`, `evaluate_specializations`, `render_parity_card`), verified directly against `pkgs/id/examples/tutorials/notes-wall/specializations.toml` across all 8 platforms in `pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs`, alongside 20 tightened live assertions in `notes-wall/verify.mjs`.
3. **6-level `PurityLevel` lattice & dual-vector composition (`IDEA-0451`, `IDEA-0615`, Phase 4 `#18437`):** `pkgs/id/crates/id-caps/src/world_caps/purity.rs` (`L1Pure..L6GathererPipeline` + fail-closed `UnscopedImpure` across all 58 production providers) and `pkgs/id/crates/id-caps/src/composition_purity.rs` (`WorldPurityVector`, `evaluate_dual_vector`, `EmbedBreach`).
4. **Reusable platform conformance kit (`IDEA-0452`, `IDEA-0529`, `IDEA-0539`, Phase 4 `#18437`):** `pkgs/id/crates/id-caps/src/conformance_kit.rs` (`run_core_conformance_kit`) and property-based algebraic tests in `pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs` (`554` `id-caps` tests passing).
5. **Content-addressed blob objects and graph-native journals (`IDEA-0450`, `IDEA-0449`, Phase 4 `#18437`):** `pkgs/id/crates/id-core/src/graph/blob_object.rs` + `pkgs/id/crates/id-store/src/blob_object_store.rs` (`id.blob/v1`, encryption/residency/dedup policies, lineage edges, `ContentStore` bridge) and `pkgs/id/crates/id-core/src/graph/journal.rs` + `pkgs/id/crates/id-store/src/graph_journal_store.rs` (`id.journal/v1`, `StrictChain` / `CausalDag`, signed checkpoints, `O(log N)` skip-links, high-water pins, anti-spam indexing; `1,145` `id-core` tests and `750` `id-store` tests passing).

All 11 corresponding inventory rows move honestly to `status = "partially-landed"` (never `"landed"`), because `id serve` admission wiring, client pre-flight endpoints, `app.toml` promotion, `ceiling_audit.rs` purity findings, and `id-worlds` store cutover remain follow-up work. See [Platform development: declarations and pre-flight](../development/platform-development.md), [App development: start with a portable guest](../development/app-development.md), [Platforms: declarations, translatability, and pre-flight](research-platforms.md), [Platforms: components, specializations, and capability composition](research-platform-composition.md), [Data: store pluralism, graph access patterns, and namespaces](research-data.md), and [Purity levels: what an app may depend on, and what a re-run needs](research-purity.md).

### Four-horizon routine-user reflection *(Speculation)*

Grounded in four routine personas — a daily local-first solo host, a shared-world collaborator running embedded layouts, a third-party platform/app author, and a multi-year community archivist:

| Horizon | Routine-user pressure *(Speculation)* | Specific gap exposed in the landed Phase 4 contracts | Follow-up ID |
| --- | --- | --- | --- |
| **3 months** | Routine app updates trigger repeated consent prompts for harmless capability narrowing — or auto-renew silently approves a wider branch or parameter | `cap_expr::evaluate_requirements` evaluates one release at a time, with no structural subsumption / clause-diff rule between old and new `CapRequirementsDoc` agreements | `IDEA-0651` |
| **3 months** | A workspace collaborator upgrades one embedded widget inside a pure layout and does not notice its slot quietly escalated from `L1Pure` to `L5FetchImpure` | `composition_purity::evaluate_dual_vector` computes `WorldPurityVector` (`self_level`, `envelope_level`) cleanly, but nothing pins an expected per-slot ceiling or renders a regression diff badge on update | `IDEA-0653` |
| **3 months** | A solo user restores a backup on a second laptop, writes a note offline, syncs, and hits `JournalStatus::Forked` | `journal.rs` and `graph_journal_store.rs` correctly detect equivocation and preserve `JournalForkProof` + high-water pins, but lack an operator workflow to inspect branches, revoke/fence the stale writer key, and unfreeze cleanly | `IDEA-0656` |
| **1 year** | Shells upgrade through new `PlatformDeclaration` epochs while worlds keep pinned `SpecializationManifest` digests, causing a `feature-extended` specialization to silently stop activating on one shell | `specialization::evaluate_specializations` evaluates one platform snapshot, with no epoch-to-epoch parity-drift detector comparing pinned manifests across shell upgrades | `IDEA-0652` |
| **1 year** | A local world graduates to a community hub or rotates keys, needing `Plaintext` / `BlobResidencyScope::Unscoped` blobs re-encrypted into `KeyedTenantAead` (`MultiTenantPartitionedAead`) and moved across `BlobResidencyScope` without breaking graph links | `blob_object.rs` models encryption, residency, dedup tiers, and `BlobLineageKind::Succeeds` (`id/succeeds`) edges, but `blob_object_store.rs` lacks an idempotent re-encryption and residency/dedup-tier migration pipeline safe against premature GC | `IDEA-0654` |
| **2–5 years** | Checkpoint witnesses retire or rotate keys over multi-year community lifetimes while raw pre-checkpoint entries grow into millions and must be compacted to cold archives | `journal.rs` validates fixed `CheckpointTrustPolicy` quorums over `JournalCheckpoint` chains, but lacks signed witness-set handover checkpoints and verifiable prefix-pruning tombstones so year-5 readers verify fast-resume trust without full cold history | `IDEA-0655` |

### Summary of the four horizons *(Speculation)*

- **3 months:** Trust is won or lost on upgrade ergonomics and honest failure recovery. Users expect capability agreements to stay quiet when strictly narrowed and shout with an exact clause diff when widened (`IDEA-0651`), embedded layouts to flag any single-slot purity escalation (`IDEA-0653`), and accidental dual-device journal forks to be resolvable without hex-editing a store (`IDEA-0656`).
- **1 year:** The ecosystem stops being one release and becomes a matrix of independently moving shells and worlds. Shell upgrades must automatically report specialization parity drift (`IDEA-0652`), and moving a world from a laptop to a community hub or rotating tenant keys must re-encrypt and migrate blobs via verified `Succeeds` (`id/succeeds`) chains (`IDEA-0654`).
- **2 years:** Third-party platforms rely on `conformance_kit` receipts rather than brand reputation, and long-lived shared worlds experience operator and witness turnover. Witness-set handover checkpoints (`IDEA-0655`) prevent key rotation from forcing every new joiner back into multi-gigabyte cold replay.
- **5 years:** Data outlives every original server and witness key. Keeping `CapExpr` small and monotonic preserves 5-year decidability; combining lineage-preserving blob migration (`IDEA-0654`) with witness-handover prefix pruning (`IDEA-0655`) feeds directly into the five-year runnable archive guarantee (`IDEA-0633`).

### Priority-order effect (Pass 1)

Appending `IDEA-0651..IDEA-0656` (`18` new symmetric edges) brings [`idea-inventory.toml`](idea-inventory.toml) to **`652` entries** and **`516` symmetric edges** (next free ID: **`IDEA-0657`**). Re-running the Tier-Partitioned Priority-Queue Kahn sort in [The ID idea inventory: every recorded idea, its dependencies, and the priority order](research-idea-inventory.md):

- **Tier 1 shifts:** `IDEA-0008` rises to Rank 10 (`21 -> 22` transitive unblocks), `IDEA-0524` rises to Rank 23 (`5 -> 6`), `IDEA-0493` rises to Rank 26 (`3 -> 5`), `IDEA-0525` rises to Rank 29, and `IDEA-0020` rises to Rank 30 (`1 -> 3`).
- **Tier 2 shifts:** `IDEA-0558` (verified fast journal replay) rises from Rank 54 to **Rank 52** (`9 -> 10` transitive unblocks); `IDEA-0655` lands at **Rank 108** and `IDEA-0654` at **Rank 112**, both unblocking `IDEA-0633` (**Rank 165**). `IDEA-0651` lands at **Rank 164**.
- **Tier 3 entries:** `IDEA-0656` (Rank 596), `IDEA-0653` (Rank 612), and `IDEA-0652` (Rank 629).

The full dated record for Pass 1 is `doc/2026-12-06T12-55-00Z_report_id-phase4-reflection-memo/README.md`.

## Change log

- 2026-12-06 (rev 1) — created: Pass 1 standing 3-month / 1-year / 2-year / 5-year routine-user reflection over the five Phase 4 foundational contracts (`id-caps`, `id-core`, `id-store`, and book/demo sync), adding `IDEA-0651..IDEA-0656` and recording the recomputed `652`-entry / `516`-edge Kahn priority shifts. Refs #18437.
