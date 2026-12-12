# AUDIT-7 Lane 4 — slice 37, sub-slice 3734

- Parent tracker: [#13879](https://github.com/developing-today/code/issues/13879)
- Umbrella: [#13871](https://github.com/developing-today/code/issues/13871)
- Queue task: 28328, part 34/50
- Audited PRs: #19345, #19346, #19347, #19348, #19349
- Read time: 2026-12-12 UTC

## Brief

> Read the full body and file patch, source issue and all comments, and later merged fixes for exactly these PRs: #19345, #19346, #19347, #19348, #19349. Apply exactly one Lane 4 outcome label per PR and post their ledger to code#13879. This is part 34/50 of parent slice 37 (sub-slice 3734).

## Method

Read each PR body and complete file patch through `fleet gh api`, then read its linked source issue body and all comments. Comment totals matched the live issue counts: #19290 (5), #19340 (2), #2803 (109), #19343 (2), #19335 (2), #18847 (36), and follow-up #19350 (12). Read each PR's full issue-comment thread (3 comments each; no review comments), the programme umbrella and tracker, and searched merged PRs for later work on #2803 and #18847. The tracker had 715 comments at first read and grew during parallel audit work; the final fresh pre-ledger read contained 749 comments. The umbrella had 150. A fresh scan found no active overlapping claim for these PR IDs or sub-slice 3734. The full API responses and comment captures are in `supplements/`.

The current PR label set was empty on all five items. The existing Lane 4 labels and descriptions were read before applying one outcome label to each PR.

## Ledger

| PR | Source issue(s) | Verdict / label | Evidence and disposition |
|---:|---|---|---|
| [#19345](https://github.com/developing-today/code/pull/19345) | [#19290](https://github.com/developing-today/code/issues/19290) | **complete** — `audit:complete` | Adds hash-only output at the four synthetic TLS test seams and the versioned artifact with fingerprints, token hashes, run ID, mismatch outcomes, and explicit synthetic/nonproduction limits. The laptop receiver remains unknown, and the artifact records that evidence gap as #19290 explicitly allows. #19290 closed after merge; issue comment 7389374302 records rerun 47181887023 (queue tests 3/3, laptop-agent 1/1). No production configuration or credentials changed. |
| [#19346](https://github.com/developing-today/code/pull/19346) | [#19340](https://github.com/developing-today/code/issues/19340), parent [#9078](https://github.com/developing-today/code/issues/9078) | **complete** — `audit:complete` | Adds the requested dated frontier record and indexes it. It records all requested rosters, the gating decision, exact remaining gates and wake condition; #19340's two comments include the merged-PR evidence comment (7389327749), and the issue closed seconds after merge. The open parent programme is expected for a bounded slice. |
| [#19347](https://github.com/developing-today/code/pull/19347) | [#2803](https://github.com/developing-today/code/issues/2803) | **completed later** — `audit:completed-later` | Adds the anchored `convert` call and a retry test. At merge, the broader #2803 client surface still lacked `accept_payment`, `snapshot`, the other binding work and full examples. Later merged work completed the surface and examples: #19353 added anchored `accept_payment`; #20431 added anchored snapshot plus both worked examples and recorded all three original acceptance criteria complete; graph conversion/swap and idempotency work landed in #19307/#19312/#19325/#19329/#19422 and #19245. #2803 remains open only for a pending-hold hook assigned to #2723, outside this PR's completed surface. |
| [#19348](https://github.com/developing-today/code/pull/19348) | [#19343](https://github.com/developing-today/code/issues/19343); contextual ref [#7079](https://github.com/developing-today/code/issues/7079) | **complete** — `audit:complete` | Adds the requested edge test. Its D1 query counter proves a verified owner reads once, while expired, missing, non-owner and forged tokens never query the ledger and are refused/proxied by the host. Runtime behavior stays unchanged. #19343 closed after merge and comment 7389403942 records exact-head run 47182152515 (new test 1/1; full file 225/225). |
| [#19349](https://github.com/developing-today/code/pull/19349) | [#19335](https://github.com/developing-today/code/issues/19335), programme [#18847](https://github.com/developing-today/code/issues/18847) | **completed later** — `audit:completed-later` | Records the post-#19336 cliff-6 run and updates the research scale chapter with the confirmed wake-herd cause. The 300- and 400-world cases finish with p99 2.350/2.593 ms; the 1,000-world case completes but sustains only ~820/s against 20,000/s. That residual was split into #19350, now closed: later PR #19452 replaced the grant queue scan, and #20641 recorded the merged-main 1,000-world check (4,999/s at 5,000 offered; over-capacity cases plateau at 8,200–9,200/s). #18847 remains open for broader multi-cliff coverage. The original record accurately states its limitation and makes no product latency guarantee. |

## Label readback

The label set is three `audit:complete` labels and two `audit:completed-later` labels (PRs #19347 and #19349). There were no new gap or bug issues to file: the residuals were tracked in #2803 and #19350, and later merged work completed them.

## Raw material

`supplements/` contains the full PR JSON, file patches and discussion comments for all five PRs; source-issue JSON and complete comment pages for the source/programme issues; and full umbrella/tracker captures. Later-PR search results for #2803 and #18847, plus #19350 and its completion PRs #19452/#20641, are preserved there as well. The exact payload set is `{19345, 19346, 19347, 19348, 19349}`: five unique IDs, no omissions, additions or duplicates.
