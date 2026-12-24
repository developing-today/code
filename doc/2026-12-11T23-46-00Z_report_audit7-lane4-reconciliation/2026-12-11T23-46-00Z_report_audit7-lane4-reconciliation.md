# AUDIT-7 Lane 4 — frozen-batch and merged-PR frontier reconciliation

## Task

Queue task 28188, “Reconcile AUDIT-7 Lane 4 scope and remaining merged PR frontier (#13879).” Its instruction is to reconcile existing Lane 4 batch receipts across the four repositories, check the merged-PR frontier, route only exact uncovered PR slices, and leave the tracker open unless the full scope is proved complete.

Acceptance requires: (1) current #13879/#13871 records and source reports read, with the repository base SHA recorded; (2) a machine-checkable receipt for all 24 frozen batches, including expected and uniquely ledgered counts, missing/extra/duplicate IDs, receipt references, and live outcome-label evidence or sourced exceptions, plus the 92-PR Fleet report; (3) every PR merged through the read time either in a frozen batch or an exact queued slice; and (4) a tracker comment naming the report path/commit, comparisons, checked-through time, and follow-on task IDs. Do not redo audits or close #13879 without the full done check.

## Read boundary and source state

- Repository base for the report artifacts: `be4985d6dd92` (main as fetched into this worktree).
- Frozen census timestamp: `2026-11-24T00:39:00Z`.
- Live tracker #13879: OPEN, 243 comments at intake. Its full comment pages and issue object are preserved under `supplements/source/issue-13879/` and `supplements/source/issue-13879.json`.
- Umbrella #13871: OPEN, 120 comments at intake. Its issue object and both comment pages are preserved under `supplements/source/issue-13871/` and `supplements/source/issue-13871.json`.
- Atlas search: `AUDIT-7 Lane 4 merged PR audit receipt 13879 13871`, query ID `01a26779-6134-7a89-82a5-f0a22cfd45d4`; no directly relevant hit. Live GitHub and repository artifacts are the state sources.

## Frozen scope

The original manifest contains 24 batches: 14 `developing-today/code`, 5 `developing-today-forks/opencode`, and 5 `developing-today-forks/openchamber`. Their frozen packet rows total 5,483; the unique packet PR IDs total 5,478 because some original packets repeat IDs. The separate `dezren39/fleet` report has 92 unique rows and is not a 25th queued batch. The code batch-3 report has 250 unique ledger rows.

`supplements/frozen-batch-inventory.json` records every packet's row count, unique count, duplicate payload IDs, receipt refs, and source-table-parser diagnostics. Some tracker receipts are aggregate summaries or use prose/list formats rather than Markdown tables, so parser non-matches are not asserted as missing audit rows. `supplements/frozen-live-outcomes.json` is the row-level reconciliation: each unique frozen PR ID is paired with its current live `audit:*` label(s) and the cited batch receipt. It reports 5,478 current label rows for the 24 batches and the Fleet ledger's 92/92 live labels matching its recorded verdicts. The 19 multi-label rows are retained as source-backed exceptions (additive `audit:bug-filed` / `audit:gap-filed`, or `audit:completed-later` alongside the prior verdict); no audit label was removed or changed without evidence.

The 2026-11-24 code census was explicitly a lower bound. A repeat-read search of all PRs merged by the frozen timestamp found 5,606 code PRs, versus 3,330 unique frozen code IDs. The 2,276 unmatched IDs are in `frozen_window_unbatched_ids`. OpenCode (1,122), OpenChamber (1,026), and Fleet (92) match their frozen unique sets at that boundary. PR #11276, absent from search indexing, was confirmed directly as merged and `audit:complete`; its direct readback is preserved. PR #11991's batch-10 ledger comment (7212768885) explicitly records `audit:complete`, but the live label was absent; the label was restored from that evidence and read back at 2026-12-12T00:09:55Z.

## Current frontier and label readback

`supplements/scripts/fetch-reconcile.py` queries merged PRs through `2026-12-11T23:58:12Z` via `fleet gh api`, in bounded windows with repeated reads. All 62 search buckets stabilized; raw pages and bucket readbacks are in `supplements/github-search/`. The frozen-set subtraction yielded 8,573 uncovered PR IDs:

| Repository                         | Missing from frozen-window census | Merged after snapshot | Total exact IDs routed |
| ---------------------------------- | --------------------------------: | --------------------: | ---------------------: |
| developing-today/code              |                             2,276 |                 5,629 |                  7,905 |
| developing-today-forks/opencode    |                                 0 |                   171 |                    171 |
| developing-today-forks/openchamber |                                 0 |                   471 |                    471 |
| dezren39/fleet                     |                                 0 |                    26 |                     26 |
| **Total**                          |                         **2,276** |             **6,297** |              **8,573** |

The exact ID arrays and live outcomes are in `supplements/frontier-summary.json`. `supplements/scripts/make-frontier-packets.py` split the set into 36 validated `feature_slice` packets (maximum 250 PRs each), all enqueued to `repo-health-code-pilot`. `supplements/frontier-task-ids.json` maps each packet to its task ID; `supplements/enqueued-tasks.json` preserves the broker responses. Tasks 28193–28228 cover the 8,573 IDs. Fleet's 26-PR slice uses the code pilot as its execution repo because the validator rejects `dezren39/fleet` as a queue execution repo; its `payload.slice.repo` remains `dezren39/fleet`, and its dedupe key is `repo-health:v1:slice:developing-today/code:issue:13879:slice-47`.

## Result and disposition

The 24 frozen inputs and 92-PR Fleet ledger are reconciled against live labels; the missed original code census scope and post-snapshot frontier are routed exactly. No PR was re-audited here. Both #13879 and #13871 remain OPEN: all 36 follow-on audit slices still need their own per-PR receipts, and the source-table parser identifies one aggregate-only receipt (code batch 4) whose row-level audit evidence is represented by the frozen ID/current-label ledger rather than a per-PR table. The 19 multi-outcome labels remain listed as sourced exceptions; no outcome was changed except the missing `audit:complete` label on #11991, restored from its existing batch ledger.

## Supplements

- `supplements/frozen-batch-inventory.json` and `supplements/frozen-live-outcomes.json` — all 24 frozen packet inputs, receipt refs, per-PR current labels, and source-backed label exceptions.
- `supplements/frontier-summary.json`, `supplements/github-search/`, and `supplements/frontier-task-ids.json` — exact merged-PR set subtraction, repeat-read API evidence, and the 36 queued task IDs.
- `supplements/new-frontier-packets/`, `supplements/packet-validation.json`, and `supplements/enqueued-tasks.json` — exact packet payloads, validator readbacks, and broker enqueue results.
- `supplements/source/` — live tracker and umbrella bodies/comments plus direct reads for search-index omission #11276 and the #11991 label repair.
- `supplements/scripts/` — strict-argument scripts used to reproduce the inventory, census, packet generation, and queue operations.
