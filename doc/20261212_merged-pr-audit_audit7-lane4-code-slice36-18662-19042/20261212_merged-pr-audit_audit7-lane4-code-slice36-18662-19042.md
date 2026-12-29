# AUDIT-7 merged-PR audit — code slice 36 (250 PRs)

## Brief

AUDIT-7 Lane 4 (MERGED-PR-AUDIT) follow-on. Audit each PR number in this packet one by one: read the full PR body and file patch, identify the spawning issue (especially Closes/Fixes), read the issue and comments, check later merged PRs before filing, apply exactly one Lane 4 outcome label, and post a per-PR ledger on code#13879. Use fleet gh for reads and the documented GitHub App write path; do not reopen issues (Lane 2 owns closure corrections). Do not redo earlier batch audits.

Repository: developing-today/code
Tracking issue: https://github.com/developing-today/code/issues/13879
Checked through: 2026-12-11T23:58:12Z
Exact PR numbers are in task 28217's `payload.slice.pr_numbers`.

## Method and evidence

- Audited all 250 unique PR IDs from task 28217's frozen packet. The exact set is in [`packet-pr-numbers.json`](supplements/packet-pr-numbers.json); the row-by-row labels and source are in [`per-pr-ledger.tsv`](supplements/per-pr-ledger.tsv).
- Read each PR body, all changed-file pages, PR conversation, review records and inline review comments. Read each identified source issue and its full comment history, with fetched page counts checked against GitHub's comment counts. Checked later merged work before classifying partial or completed-later outcomes.
- Checked the tracker and umbrella for competing claims and receipts before each batch. The 250 row set in the tracker receipts has no missing, extra or duplicate packet IDs. The packet includes no PR outside its frozen ID set.
- Applied and read back exactly one current `audit:*` label per PR. The all-250 label comparison found one mismatch on #18927; its current label was corrected to `audit:completed-later`, then read back against the ledger row.
- Tracker receipts: original progress receipts #7640563834, #7640809757, #7641073055, #7641105730, #7641592334, #7641643249, #7641699091, #7641727033, #7641792800, #7641814261, #7641832953, #7641851703, #7641880151, #7641898358, #7641929527, #7642035141; this run's batch receipts #7642690013, #7642705900, #7642729279, #7642761016, #7642810303, #7642979778, #7642993261, #7642996966, #7643009555, #7643019253 and #7643067293. Their complete captured comment bodies are in [`tracker-comments.json`](supplements/tracker-comments.json).
- Closure-correction pointers were sent to umbrella #13871 for #18727/#18726, #19005/#18853 and #19012/#18848. Those issues were not reopened. The cost/audience gap from #18853 is now tracked by #23196 and task #28281; the PR row that surfaced it is `audit:gap-filed`.
- Capture completeness and response counts are in [`capture-manifest.json`](supplements/capture-manifest.json). Full PR/issue API captures are in [`slice36-full-captures.tar.gz`](supplements/slice36-full-captures.tar.gz).

## Outcome labels

| Label                   | Count | Meaning                                                                          |
| ----------------------- | ----: | -------------------------------------------------------------------------------- |
| `audit:complete`        |    99 | PR fully implements its spawning issue or stated intent.                         |
| `audit:completed-later` |    75 | A later merged PR completed the remaining acceptance.                            |
| `audit:partial`         |    63 | The PR leaves a remainder that is still tracked or was routed to closure review. |
| `audit:no-issue`        |    12 | No spawning issue; judged on stated intent.                                      |
| `audit:gap-filed`       |     1 | An untracked gap from the PR's source issue was filed and queued.                |

## Notable partials and later completions

- #18727 remains `audit:partial`: its issue acceptance requires a full S1 run, while the record confirms only the 60-sample smoke run and says both full dispatches never placed. Closure review owns any correction.
- #19005 remains `audit:partial`: it adds journaled chat-rate refusals, while #18853 also requires grant cost/audience terms and report/block records. The missing cost/audience semantics are now #23196/task #28281; #18970 carries the `audit:gap-filed` label.
- #19012 remains `audit:partial`: it tests offline journal/graph export but does not validate the self-host shape against a real deployment as #18848 requires. The issue is flagged for closure review.
- Later completion relationships are recorded per row, including #18736→#18793, #18738→#20179, #18739→#19095, #18998→#19021, #18991/#19014→#19387/#19438, and the later #15538 tenant D1 work.

## Queue disposition

Task 28217 completed after the full 250-ID ledger and label oracle passed. Task 28281 is the live follow-up for #23196. The tracking issue #13879 remains open for its other repository slices.

## Per-PR ledger

See [`per-pr-ledger.tsv`](supplements/per-pr-ledger.tsv) for all 250 source-issue references, labels, tracker receipt IDs and evidence summaries.
