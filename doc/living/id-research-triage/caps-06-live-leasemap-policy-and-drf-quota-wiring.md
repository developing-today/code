# Research-Inventory Triage -- Capabilities Part 6: Live WorldHub LeaseMap, LeasePolicyTable, and DrfScheduler Wiring

- **Snapshot commit**: `387f94106af4a7fecfc58a5b54d95f7802ff4b90`
- **Generated (UTC)**: `2026-12-29T02:29:00Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Continuation note**: Published under `20788-b11` (`offset-producer-seat`) following `#20793` exhaustion (`FOCUS-EXHAUSTED.md`).
- **Scope**: 1 previously untriaged `capabilities` entry from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0684`).
- **Dedupe evidence**: Checked open GitHub issues via `repo:developing-today/code is:issue is:open IDEA-0684 OR LeasePolicyTable OR DrfScheduler`. Found direct umbrella tracker `#27653` (total=1).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (1 Entry)

| Entry ID    | Tier | Disposition                                             | Target Packet / Existing Issue / Reason                                                                                                                                                                                                                 |
| ----------- | ---- | ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0684` | 2    | **Deduped -> `#27653`; backfill `idea-inventory.toml`** | Umbrella issue `#27653` already tracks `IDEA-0684` (live WorldHub `LeaseMap` renewal loops, `LeasePolicyTable` admission, and `DrfScheduler` `QuotaCap` runtime wiring). `idea-inventory.toml` still lists `status = "recorded"` with no `issues` link. |

## 2. Dedupe & Link-Backfill Record

### Entry `IDEA-0684`: Live WorldHub `LeaseMap` renewal loops, `LeasePolicyTable` admission, and `DrfScheduler` `QuotaCap` runtime wiring

- **Surviving GitHub issue (do NOT file duplicate)**:
  - Primary umbrella: `#27653` (_feat(id): implement Pass 4 reflection roadmap (IDEA-0683..IDEA-0687): Parity Card UX, live WorldHub LeaseMap/DRF, blob GC scheduler, handover gossip, and offline IDBUNDLE/2 verifier_)
- **Recommended `pkgs/id/book/research/idea-inventory.toml` backfill**:
  - Update `IDEA-0684` from `status = "recorded"` (no `issues`) to `status = "open-issue"` and `issues = [27653]`.
- **Grounded source pointers**:
  - `pkgs/id/book/research/research-reflection-memo.md`
  - `pkgs/id/crates/id-core/src/jini_lease/mod.rs`
  - `pkgs/id/crates/id-caps/src/lease_policy/mod.rs`
  - `pkgs/id/crates/id-caps/src/quota_cap/drf.rs`
- **Dependencies / Unblocks**: Depends on `IDEA-0542`, `IDEA-0639`; unblocks `IDEA-0637`.
- **Child decomposition sketch (only if `#27653` is split into standalone PRs)**:
  1. Wire `id-core::jini_lease` `LeaseMap` background batch renewal loops into `id serve`, `WorldHub`, agent delegation, and grant-hold runtimes.
  2. Enforce `id-caps::lease_policy::LeasePolicyTable` admission checks while preserving non-expiring local owner and petname invariants by default.
  3. Integrate `id-caps::quota_cap::DrfScheduler` with async `QuotaCapToken` propagation and end-to-end fairness/expiry integration tests.
