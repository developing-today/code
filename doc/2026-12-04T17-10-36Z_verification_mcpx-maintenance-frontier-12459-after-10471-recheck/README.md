# Verification — mcpx maintenance frontier (#12459) after the #10471 recheck dispatch

- Slice issue: #19720 (bounded slice of programme tracker #12459, cut per CORE §5 — the tracker itself is never the draw)
- Lane: 1037-J, alpha DRIVE, 2026-12-04
- Verified: 2026-12-04 ~16:42–17:25Z, firsthand via `fleet gh` (gate: spaced 3-leg `fleet gh api rate_limit` PASS 3/3 — 16:42:26Z / 16:43:41Z / 16:44:58Z, each rc=0 with parseable JSON on disk, core remaining 5810 → 5786 → 5772)
- Method: tracker body + ALL 13 comments read (FULL claim-scan — no live claim), native sub-issue roster read live (2 children before this slice), ALL 75 comments of the sole open child #10471 read, and the recheck workflow run 47324615500 read live via the Actions API this lane.

## Finding

The standing wake for this tracker ("#10471 closes or a new native sub-issue appears") has **not** fired in its strict form — #10471 is still open and the roster holds no new sub-issue. But the sole open child moved materially, and this slice's live readback changes the picture the last wake-check (lane 1607-J, 2026-12-03T22:41:49Z) left:

- **#10471 (mcpx CI over budget, rolling) — progress note 2026-12-04T11:23:25Z (task 23683).** Its old PR-bound target dissolved: #13481 is closed and PR #15609 is merged at `1685021135b274e674ceb775371eeb2390522a6d`. A post-#13481 full-leg recheck of `mcpx.yml` was dispatched on main `8fed1e20034a765b13a3c549130f2e48cb5cb912` as run [47324615500](https://github.com/developing-today/code/actions/runs/47324615500), with the budget gate unchanged (420s / 840s).
- **New firsthand fact this lane:** run 47324615500, read live after completion, ended **status=completed, conclusion=cancelled** (created 2026-12-04T11:22:20Z, updated 2026-12-04T12:27:39Z). It therefore produced **no timing or test verdict**: the recheck the progress note dispatched cannot satisfy or refute #10471.
- Criterion 1 of #10471 thus still stands on the last completed measurement (lane 1811-B-AG, 2026-12-03T01:32:24Z): median longest leg 3407s over the last 5 completed `mcpx.yml` runs — ~8× the 420s budget, with the `stress: nightly full suite (race/shuffle/repeat)` legs failing, owned by the #18294 lane (oc-code-03). No budget or coverage change is proposed by this slice.

| Child                                        | State  | updated_at           | Verdict                                                                                                                                                                                                                 |
| -------------------------------------------- | ------ | -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| #10471 mcpx CI over budget (rolling)         | OPEN   | 2026-12-04T11:23:26Z | **Moved, not closed.** Recheck run 47324615500 cancelled without a verdict (this lane's live read). Criterion 1 unmet on last completed measurement. Not drawn — its stress-leg failure is owned by #18294's live lane. |
| #18285 mcpx maintenance roster linkage slice | CLOSED | 2026-12-01T19:56:23Z | Unchanged.                                                                                                                                                                                                              |

Roster: 3 native children with this slice added (1 closed / 2 open at filing). This tracker remains the standing per-project mcpx maintenance home under programme #8993, open by design; it closes only when #8993 ends.

## Wake for the next programme lane (re-armed)

- A full-leg `mcpx.yml` recheck run on current main **completes** (not cancelled) and its `basic: test` durations are recorded on #10471 — then re-verdict criterion 1 against the 420s budget.
- Or #10471 closes, or a new recurring mcpx maintenance follow-up is filed as a native sub-issue here.

## Scope note

This record changes no code and draws no child. Evidence files are retained in the lane scratch `~/workspace/work-loop/scratch-1037J-dec04/` and summarised in the lane record `~/workspace/work-loop/runs/2026-12-04-1037-alpha-J.md`.

Author: Archer, lane 1037-J.
