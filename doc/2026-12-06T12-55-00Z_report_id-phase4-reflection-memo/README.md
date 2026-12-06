# ID Phase 4 Standing Routine-User Reflection Memo (3 Months / 1 Year / 2 Years / 5 Years)

- **Date:** 2026-12-06T12:55:00Z
- **Kind:** Dated immutable reflection report (`Refs #18437`, Phase 4 / Track H standing reflection loop per `PROMPT.md` §0, §Track H, §Phase 4)
- **Branch / Phase 4 Slices Reflected On:** `feat/id-integrity-and-fanout` — `id-caps` (`cap_expr`, `specialization`, `PurityLevel`, dual-vector `composition_purity`, `conformance_kit`), `id-core` + `id-store` (`id.blob/v1` + `BlobObjectStore`, `id.journal/v1` + `GraphJournalStore`), and book/demo sync (`notes-wall` 20-check verification polish)
- **Living Book Companion:** [`pkgs/id/book/research/research-reflection-memo.md`](../../pkgs/id/book/research/research-reflection-memo.md)
- **Inventory & DAG Synced in Same Pass:** [`pkgs/id/book/research/idea-inventory.toml`](../../pkgs/id/book/research/idea-inventory.toml) (`652` canonical entries `IDEA-0001..IDEA-0656`, `516` symmetric edges, `11` rows promoted to `partially-landed`, `6` reflection follow-ups `IDEA-0651..IDEA-0656`) and [`pkgs/id/book/research/research-idea-inventory.md`](../../pkgs/id/book/research/research-idea-inventory.md)

---

## 1. Evidence Baseline: What Actually Landed in Phase 4

Every reflection item below is anchored in code that compiled and passed tests on `feat/id-integrity-and-fanout` (never assumed or extrapolated as shipped runtime wiring):

| Phase 4 Slice | Crate / Surface | Landed Rust Modules & Tests | Promoted Inventory Rows (`partially-landed`) | What Remains Follow-Up (Not Shipped) |
| --- | --- | --- | --- | --- |
| Capability-requirement expressions & expression pre-flight | `id-caps` | [`cap_expr.rs`](../../pkgs/id/crates/id-caps/src/cap_expr.rs), [`preflight.rs`](../../pkgs/id/crates/id-caps/src/preflight.rs) (`preflight_with_expr`), [`platform_conformance_kit.rs`](../../pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs) | `IDEA-0446`, `IDEA-0534` | Wire `preflight_with_expr` into `id serve` join/admission and `SessionCapabilityAgreement` handshake (`IDEA-0583`) |
| Platform specialization manifest parser, validator & parity-card evaluator | `id-caps` + `notes-wall` | [`specialization.rs`](../../pkgs/id/crates/id-caps/src/specialization.rs), [`platform_conformance_kit.rs`](../../pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs) (live 8-platform test on [`notes-wall/specializations.toml`](../../pkgs/id/examples/tutorials/notes-wall/specializations.toml)) | `IDEA-0447`, `IDEA-0533` | Promote `[specializations]` into `AppManifest` (`app.toml`), serve HTTP/Gemini pre-flight endpoints, refuse undeclared host specializations |
| 6-level `PurityLevel` lattice & Dual-Vector embed/integrate composition | `id-caps` | [`world_caps/purity.rs`](../../pkgs/id/crates/id-caps/src/world_caps/purity.rs) (58-provider bijection + fail-closed `UnscopedImpure`), [`composition_purity.rs`](../../pkgs/id/crates/id-caps/src/composition_purity.rs) (`WorldPurityVector`, `evaluate_dual_vector`, `EmbedBreach`) | `IDEA-0451`, `IDEA-0615` | Purity findings in `ceiling_audit.rs`, `sandbox.rs` determinism pinning (`IDEA-0616`), `RuntimeMemoCache` (`IDEA-0617`), `ID-PCAP-v1` (`IDEA-0620`) |
| Reusable platform conformance kit | `id-caps` | [`conformance_kit.rs`](../../pkgs/id/crates/id-caps/src/conformance_kit.rs), [`platform_conformance_kit.rs`](../../pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs) (`554` `id-caps` tests passing) | `IDEA-0452`, `IDEA-0529`, `IDEA-0539` | Full starter-app multi-shell visual/semantic diff runner (`IDEA-0634`), fantasy-console external examinees (`IDEA-0453`) |
| Content-addressed blob-as-graph-object contract & `redb` store (`id.blob/v1`) | `id-core` + `id-store` | [`blob_object.rs`](../../pkgs/id/crates/id-core/src/graph/blob_object.rs), [`blob_object_store.rs`](../../pkgs/id/crates/id-store/src/blob_object_store.rs) (`ContentStore` bridge, lineage, dedup/residency/encryption validation) | `IDEA-0450` | `id-worlds` / `id serve` integration, S3/R2 object tier (`IDEA-0494`), partitioned cross-peer GC (`IDEA-0519`, `IDEA-0560`) |
| Graph-native linked-list journal contract & `redb` store (`id.journal/v1`) | `id-core` + `id-store` | [`journal.rs`](../../pkgs/id/crates/id-core/src/graph/journal.rs), [`graph_journal_store.rs`](../../pkgs/id/crates/id-store/src/graph_journal_store.rs) (`StrictChain` & `CausalDag`, witness checkpoints, `O(log N)` skip-links, high-water pins, anti-spam index) | `IDEA-0449` | `id-worlds` runtime journal cutover, parallel Ed25519 batch verify (`IDEA-0558`), group-commit compaction (`IDEA-0626`) |

**Epistemic note (per `PROMPT.md` §0):** Everything in Section 1 is verified code fact (`554` `id-caps` tests, `1,145` `id-core` tests, `750` `id-store` tests passing [plus 1 pre-existing upstream `rusqlite` lock-guard failure on `origin/main`], `20/20` `notes-wall` runtime checks). Everything in Sections 2 and 3 below regarding user expectations and failure modes at 3 months, 1 year, 2 years, and 5 years is **explicitly marked speculation** — structured design projections derived from the landed contracts rather than observed production telemetry.

---

## 2. Routine-User Personas Grounding This Pass

To keep the reflection concrete across all four ID hosting shapes (solo server, friend by iroh ticket, community hub, hosted backstop), this memo evaluates the five landed contracts from four routine-user perspectives:

1. **Daily Local-First User (Maya):** Runs `id serve` on a laptop, invites friends via iroh tickets, pins notes and media blobs locally, and upgrades apps routinely without reading TOML by hand.
2. **Shared-World Collaborator & Workspace Host (Devon):** Runs a multi-slot layout embedding pure tools alongside an `L5FetchImpure` feed widget for a 50–200 member community across web, terminal, and Gemini clients.
3. **Third-Party Platform & App Author (Priya):** Maintains a custom shell or fantasy-console platform declaration (`PlatformDeclaration`), publishes `notes-wall`-style multi-platform Roc apps with one declared specialization, and relies on `conformance_kit` to prove compatibility.
4. **Long-Horizon Community Archivist (Sam):** Keeps 2–5 years of community journals (`id.journal/v1`), checkpoint witness chains, and media lineage graphs (`id.blob/v1`) readable and migratable across hardware, encryption keys, and residency boundaries.

---

## 3. Standing Reflection Across the Four Horizons *(Speculation)*

### 3.1 After 3 Months: First-Contact Trust, Renewal Fatigue, and Early Friction

*(Speculation — routine-user projection over `cap_expr.rs`, `composition_purity.rs`, and `journal.rs`.)*

- **Capability-expression renewal fatigue vs silent widening (`cap_expr.rs`):** Once `preflight_with_expr` runs on real worlds, Maya and Devon will upgrade apps every few weeks. Today `evaluate_requirements` produces a deterministic `EvalOutcome` and `ShortfallNode` tree for a single snapshot, but has no structural subsumption or diff rule across versions. If every app update that *narrows* a `ParamVal` or adds a lower-priority `Prefer` fallback re-prompts the user, users will click through warnings out of fatigue. Conversely, if a client auto-renews an agreement without comparing clauses, an app could silently widen a parameter or promote an optional clause to required. **Follow-up surfaced:** `IDEA-0651` (capability-expression agreement diffing and silent-narrowing approval policy).
- **Embedded-slot purity trust (`composition_purity.rs`):** `evaluate_dual_vector` already keeps `self_level` separate from `envelope_level` so embedding an `L5FetchImpure` widget inside an `L1Pure` layout does not taint the host's own contract, and `EmbedBreach` rejects cross-slot proxy attempts. Within 3 months, however, Devon will replace or upgrade a single embedded slot and expect the shell to warn specifically: *"Slot 3 (`weather-card`) escalated from `L1Pure` to `L5FetchImpure`; layout `self_level` remains `L1Pure`."* Without a pinned `WorldPurityVector` ceiling and per-slot diff badge, a silent dependency bump inside one widget erodes trust in the whole purity system. **Follow-up surfaced:** `IDEA-0653` (purity-envelope regression gate and per-slot diff badges for embedded worlds).
- **Accidental offline fork recovery (`journal.rs` + `graph_journal_store.rs`):** `fold_strict_chain` and `fold_causal_dag` correctly detect equivocation and freeze the journal with `JournalStatus::Forked { fork_seq, fork_point, proof }` (carrying a canonical `JournalForkProof`) while `pin_high_water` prevents silent rollback. Within 3 months, a routine solo user like Maya who restores a backup on a second laptop and writes one note before syncing will hit `JournalStatus::Forked` in real life. A cryptographic freeze without an operator-facing workflow to inspect the two equivocating entries, choose or merge the surviving branch, retire the stale device key, and unfreeze cleanly will feel like permanent data loss. **Follow-up surfaced:** `IDEA-0656` (operator-facing journal fork-proof reconciliation and branch-reintegration UX).

### 3.2 After 1 Year: Upgrade Drift, Storage Lifecycle, and Cross-Shell Parity

*(Speculation — routine-user projection over `specialization.rs`, `conformance_kit.rs`, and `blob_object.rs`.)*

- **Specialization parity drift across shell upgrades (`specialization.rs` + `conformance_kit.rs`):** Priya declares `local-export-folder` (`requires_capabilities = ["fs.sandbox.write"]`, `divergence = "feature-extended"`) in `specializations.toml`, and `evaluate_specializations` verifies all 8 platforms cleanly on day one. After a year, shells upgrade through new `PlatformDeclaration` epochs — one shell drops or renames a capability, or changes how a `semantic/1` action renders. Because `SpecializationManifest` is pinned by digest against the app release while `PlatformDeclaration` advances independently, an entry can quietly stop activating (`missing_capabilities` non-empty) or violate its `other_platform_behavior` promise without either author noticing until users complain. **Follow-up surfaced:** `IDEA-0652` (specialization parity-drift detector across shell and platform upgrades).
- **Blob re-encryption and residency/dedup-tier promotion (`blob_object.rs` + `blob_object_store.rs`):** `BlobObjectV1` validates `BlobEncryptionProfile` and `BlobResidencyScope`, `BlobDeduplicationTier::validate_for_blob` enforces deduplication-tier compatibility, and `BlobLineageGraph` tracks `BlobLineageKind::Succeeds` (`id/succeeds`) / `BlobLineageKind::DerivesFrom` edges. After a year, Maya moves a personal world (`BlobResidencyScope::Unscoped` + `LocalSingleUserPlaintext` dedup + `Plaintext`) onto a community hub (`BlobResidencyScope::Scoped { jurisdictions }` + `MultiTenantPartitionedAead` + `KeyedTenantAead { key_epoch }`), or Devon rotates a tenant `key_epoch` after a device loss. Today there is no idempotent workflow to re-encrypt existing blobs, switch dedup/residency tiers, emit verified `Succeeds` edges for each `LogicalBlobId`, and defer physical GC of old ciphertexts until every referencing peer has caught up. **Follow-up surfaced:** `IDEA-0654` (blob re-encryption, dedup-tier promotion, and residency-scope migration workflow).

### 3.3 After 2 Years: Multi-Host Ecosystem, Witness Churn, and Scale Discipline

*(Speculation — routine-user projection over `journal.rs`, `conformance_kit.rs`, and `blob_object_store.rs`.)*

- **Checkpoint witness churn (`journal.rs`):** `JournalCheckpoint` chains and `CheckpointTrustPolicy` already allow `< 50 ms` fast-resume joins when witness quorums attest `chain_acc_hash`. Over 2 years of a community world, witness operators leave, rotate hardware keys, or move hubs. Without signed witness-set handover checkpoints that link epoch `k`'s quorum to epoch `k+1`'s quorum inside the journal itself, Sam's 2-year-old world forces every new member to fall back to cold full-chain replay from genesis — re-hitting Track H Cliff 3. **Follow-up surfaced:** `IDEA-0655` (journal checkpoint witness-set rotation and archival compaction without trust-chain breaks).
- **Conformance kit as third-party ecosystem currency (`conformance_kit.rs`):** By year 2, third-party platform authors (fantasy consoles, Kitty+companion hosts, custom mobile shells) will expect `run_core_conformance_kit` plus `IDEA-0634` (`id world test-matrix`) to emit machine-verifiable receipts attached to their `PlatformDeclaration`, so users judge compatibility by reproducible kit evidence rather than reputation — and detect parity drift (`IDEA-0652`) automatically on every shell release.

### 3.4 After 5 Years: Archival Readability, Prefix Pruning, and Zero Bit-Rot

*(Speculation — routine-user projection over `journal.rs`, `blob_object.rs`, and `IDEA-0633`.)*

- **Verifiable prefix pruning for multi-million-entry journals (`journal.rs` + `graph_journal_store.rs`):** Even with `O(log N)` `skip_prev` bisection (`bisect_to_seq`), a 5-year active community world accumulates tens of millions of raw entries (`10^7+`). Sam needs to compact pre-checkpoint raw entries into cold `IDBUNDLE/2` (`IDEA-0647`) or Parquet (`IDEA-0495`) archives while keeping live nodes small, *and* still prove to a fresh peer joining in year 5 that the surviving checkpoint chain descends authentically from `JournalGenesis` across multiple witness rotations. That requires verifiable prefix-pruning tombstones tied to witness-handover checkpoints (`IDEA-0655`), directly feeding `IDEA-0633` (Five-year runnable archive guarantee).
- **Cryptographic agility and lineage-preserving blob archives (`blob_object.rs`):** Over 5 years, encryption profiles rotate (`BlobEncryptionProfile::KeyedTenantAead { key_epoch }`, `GroupE2ee { group_epoch }`, and future AEAD suites) and jurisdictions change (`BlobResidencyScope`). Because `LogicalBlobId` is decoupled from raw ciphertext `content_id` via `BlobLineageKind::Succeeds` (`id/succeeds`) edges, Sam can migrate an archive cleanly (`IDEA-0654`) without rewriting every note or world link that points at the logical blob — provided the migration workflow preserves lineage verification end to end (`IDEA-0633`).
- **Small, monotonic capability expressions outlive shells (`cap_expr.rs`):** Keeping `CapExpr` deliberately monotonic (no `Not`, bounded depth `MAX_EXPR_DEPTH`, bounded nodes `MAX_EXPR_NODES`) means a 2026 requirement document remains decidable and explainable in 2031 even after new capabilities and shells appear, as long as agreement diffs (`IDEA-0651`) and 5-stage deprecation (`IDEA-0650`) stay in sync.

---

## 4. Concrete Follow-Up Inventory Entries & Priority-Order Impact

Six genuinely non-duplicate `IDEA-####` entries were appended contiguously to [`pkgs/id/book/research/idea-inventory.toml`](../../pkgs/id/book/research/idea-inventory.toml) using the Placeholder-ID protocol (no live `gh issue create`, no `issues` field until filed), with 100% bidirectional `depends_on <-> unblocks` symmetry:

| ID | Tier | Area | Size | Horizon | `depends_on` | `unblocks` | Recomputed Global Rank | Title |
| --- | ---: | --- | --- | --- | --- | --- | ---: | --- |
| `IDEA-0651` | 2 | `capabilities` | `M` | 3m / 1y | `IDEA-0446, IDEA-0534, IDEA-0583` | `—` | 164 | Capability-expression agreement diffing and silent-narrowing approval policy |
| `IDEA-0652` | 3 | `platforms` | `M` | 1y / 2y | `IDEA-0447, IDEA-0529, IDEA-0533` | `—` | 629 | Specialization parity-drift detector across shell and platform upgrades |
| `IDEA-0653` | 3 | `capabilities` | `M` | 3m / 1y | `IDEA-0451, IDEA-0615` | `—` | 612 | Purity-envelope regression gate and per-slot diff badges for embedded worlds |
| `IDEA-0654` | 2 | `store-and-data` | `L` | 1y / 5y | `IDEA-0020, IDEA-0450, IDEA-0560` | `IDEA-0633` | 112 | Blob re-encryption, dedup-tier promotion, and residency-scope migration workflow |
| `IDEA-0655` | 2 | `store-and-data` | `L` | 2y / 5y | `IDEA-0449, IDEA-0558, IDEA-0638` | `IDEA-0633` | 108 | Journal checkpoint witness-set rotation and archival compaction without trust-chain breaks |
| `IDEA-0656` | 3 | `store-and-data` | `M` | 3m / 2y | `IDEA-0126, IDEA-0449` | `—` | 596 | Operator-facing journal fork-proof reconciliation and branch-reintegration UX |

### Effect on the Unified DAG and Priority Order

Re-running Tier-Partitioned Min-Heap Priority-Queue Kahn's Topological Sort across the updated **`652`-entry, `516`-edge** symmetric DAG (`0` cycles, `0` dangling IDs, `100%` symmetry, `0` `landed -> actionable` edges, `0` new Tier 1 -> Tier > 1 edges):

- **Status promotions (`11` rows -> `partially-landed`):** `IDEA-0446`, `0447`, `0449`, `0450`, `0451`, `0452`, `0529`, `0533`, `0534`, `0539`, and `0615` stay actionable (because runtime/shell/wire integration remains) while accurately recording their landed Rust contract and `redb` store modules in `sources`.
- **Priority shifts caused by the 18 new reflection edges:**
  - In **Tier 1**: `IDEA-0008` rises from Rank 11 to **Rank 10** (`trans_unblocks`: 21 -> 22); `IDEA-0524` rises from Rank 24 to **Rank 23** (`5 -> 6` via `IDEA-0529 -> IDEA-0652`); `IDEA-0493` rises from Rank 28 to **Rank 26** (`3 -> 5` via `IDEA-0560 -> IDEA-0654 -> IDEA-0633`); `IDEA-0525` rises from Rank 30 to **Rank 29**; `IDEA-0020` rises from Rank 33 to **Rank 30** (`1 -> 3` via `IDEA-0654 -> IDEA-0633`).
  - In **Tier 2**: `IDEA-0558` (verified fast journal replay) rises from Rank 54 to **Rank 52** (`trans_unblocks`: 9 -> 10, `direct`: 2 -> 3 via `IDEA-0655`); `IDEA-0655` enters at **Rank 108** and `IDEA-0654` at **Rank 112**, both scheduled ahead of `IDEA-0633` (**Rank 165**), ensuring multi-year witness rotation and blob re-encryption/residency migration land before the 5-year archive guarantee is declared complete.
- **Next free contiguous ID:** **`IDEA-0657`**.

---

## 5. Sources

- Commissioning prompt (`PROMPT.md` §0, §Track H, §Phase 4): [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](../2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md)
- Phase 1 Track H baseline reflection: [`doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md`](../2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md)
- Phase 2 aggregation record: [`doc/2026-12-03T00-15-00Z_design_id-phase2-aggregation/README.md`](../2026-12-03T00-15-00Z_design_id-phase2-aggregation/README.md)
- Landed Phase 4 Rust contracts (`#18437`): `pkgs/id/crates/id-caps/src/{cap_expr.rs,preflight.rs,specialization.rs,world_caps/purity.rs,composition_purity.rs,conformance_kit.rs}`, `pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs`, `pkgs/id/crates/id-core/src/graph/{blob_object.rs,journal.rs}`, `pkgs/id/crates/id-store/src/{blob_object_store.rs,graph_journal_store.rs}`.
- Living book chapters updated in lockstep: [`pkgs/id/book/research/research-reflection-memo.md`](../../pkgs/id/book/research/research-reflection-memo.md), [`pkgs/id/book/research/research-idea-inventory.md`](../../pkgs/id/book/research/research-idea-inventory.md), [`pkgs/id/book/development/platform-development.md`](../../pkgs/id/book/development/platform-development.md), [`pkgs/id/book/development/app-development.md`](../../pkgs/id/book/development/app-development.md).
