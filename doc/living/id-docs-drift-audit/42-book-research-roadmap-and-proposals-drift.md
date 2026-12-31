# ID Docs-vs-Code Drift Audit: Slice 42 (`research/five-year-roadmap.md`, `research/native-platform-experiments.md`, `research/ordered-pickup.md`, `research/proposal-review.md`)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b13` (Series 3)
- **Base SHA:** `2f1c6bd2a66799d168d8d6f165e7df421cc52077`
- **Audited docs:**
  - `pkgs/id/book/research/five-year-roadmap.md`
  - `pkgs/id/book/research/native-platform-experiments.md`
  - `pkgs/id/book/research/ordered-pickup.md`
  - `pkgs/id/book/research/proposal-review.md`
- **Summary:** 8 claims checked -- 8 holds, 0 drifted, 0 unverifiable.

## Claim Table

| #   | Source doc                                | Claimed behavior / count                                                                                   | Code / artifact evidence at base SHA                                           | Verdict |
| --- | ----------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ | ------- |
| 1   | `research/five-year-roadmap.md`           | Links to `ordered-pickup.md` and the idea inventory (`idea-inventory.toml` / `research-idea-inventory.md`) | Linked files exist under `pkgs/id/book/research/`                              | HOLDS   |
| 2   | `research/five-year-roadmap.md`           | Historical December 12 roster and PR #24489 137-manifest evidence index references                         | Explicitly dated as historical milestones rather than live HEAD counts         | HOLDS   |
| 3   | `research/native-platform-experiments.md` | References `crates/id-native-shell/src/form.rs`                                                            | Exists at `pkgs/id/crates/id-native-shell/src/form.rs` (652 lines)             | HOLDS   |
| 4   | `research/native-platform-experiments.md` | Experiment baseline pinned to commit `e5257225` with December 11 hypotheses and December 12 results        | Explicitly dated and commit-pinned historical experiment record                | HOLDS   |
| 5   | `research/ordered-pickup.md`              | Anchors 18 priorities to the December 12, 2026 census snapshot plus post-census deltas                     | Explicitly framed as a dated census snapshot with delta section                | HOLDS   |
| 6   | `research/proposal-review.md`             | `evidence/proposal-review-2026-12-12.csv` has 64 rows: 52 `copy`, 8 `chain`, 4 `same`                      | Exact match verified by CSV parse: 64 rows (`copy`: 52, `chain`: 8, `same`: 4) | HOLDS   |
| 7   | `research/proposal-review.md`             | Links to `evidence/proposal-reconciliation-2026-12-13.csv` and `idea-inventory.toml`                       | Both exist (`proposal-reconciliation-2026-12-13.csv` has 65 rows)              | HOLDS   |
| 8   | `research/proposal-review.md`             | References `pkgs/id/scripts/proposal_readback.py`                                                          | Exists at `pkgs/id/scripts/proposal_readback.py` (189 lines)                   | HOLDS   |

## Drifts to Follow Up

None. All 8 checked claims across these 4 research chapters hold against `HEAD` at `2f1c6bd2a66799d168d8d6f165e7df421cc52077`.
## Schedule-registry cross-reference

Recurring ID documentation, check, and drift-census jobs adjacent to this docs-vs-code drift audit slice are tracked in [doc/fleet-schedule-registry.md](../../fleet-schedule-registry.md):

- **Surface 4 (GitHub Actions schedules):**
  - `id-docs.yml` (`17 7 * * *` daily UTC + `workflow_dispatch`).
  - `id-check.yml` (`41 8 * * *` daily UTC + `workflow_dispatch`).
  - `code-book-docs.yml` (`17 7 * * *` daily UTC + `workflow_dispatch`).
  - `drift-census.yml` (`17 8 * * *` daily UTC + `workflow_dispatch`).
