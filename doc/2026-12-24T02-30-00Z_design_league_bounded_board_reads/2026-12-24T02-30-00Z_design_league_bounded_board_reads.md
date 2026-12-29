# Bounded public leaderboard reads (#27997)

## Intent

A cold public board read in `pkgs/id-explorer/src/league.mjs` selects every ended run with a score for one app and cohort from D1 `runs_public`, checks each row's receipt, then keeps the best row per player in five buckets (verified/audited, self-reported, step-assisted, offline, offline step-assisted) and returns the top 100 of each. The cost grows with every run ever recorded for the cohort, not with the 100 rows returned. Goal from #27997: under 10 ms p99 cold, under 1 ms on a cache hit, at 2k, 20k and 200k rows.

## What was measured

`scripts/measure-league.mjs` (added in #29700) fills an in-memory `runs_public` with verified rows carrying fixture receipts and times reads. Node 24 on a GitHub-hosted runner, 200 samples, after #29700:

|    Rows | Cold p50 | Of which SQL | Receipt checks per cold read | Warm p50 |
| ------: | -------: | -----------: | ---------------------------: | -------: |
|   2,000 |  15.6 ms |       7.7 ms |                            0 |  0.19 ms |
|  20,000 |   549 ms |        95 ms |                       20,000 |  0.20 ms |
| 200,000 | 6,566 ms |     1,459 ms |                      200,000 |  0.12 ms |

- The query already uses the `runs_public_board_rank` partial index, so the plan is not the problem.
- Warm reads hit the 5-second board cache and already meet the 1 ms target.
- The verified-proof cache holds 4,096 runs. Any larger board misses on every row of every cold read and re-checks each receipt: a canonical JSON hash plus, in production, an Ed25519 verification.
- Even with free receipt checks, a cold read moves every row out of D1. At 200,000 rows that is about 200 MB of row data per read, so no in-isolate fix reaches the target.

## Why an early stop is not exact today

Rows arrive ordered by score, so the first idea is to stop once each bucket has 100 players. Two current rules prevent an exact early stop:

1. Ranking compares trust before score: an audited row with a lower score ranks above a verified row with a higher one. A verified bucket full of verified rows never closes while an audited row could still follow.
2. A row whose flags look clean but whose receipt fails is demoted to the self-reported bucket. On a board of verified runs, the self-reported bucket stays empty, so every remaining row could still be a failed receipt that belongs in it. Excluding the row would need its receipt checked, which is the cost being avoided.

So any bounded read must either keep a structure maintained at write time, or change rule 2 for rows outside the materialized set.

## Proposal

Keep a per-cohort candidate table maintained on the write path, and read only from it.

- New D1 table `runs_board_best(app_id, settings_hash, bucket, owner, competition, run_id, score, updated_at, trust)` with primary key `(app_id, settings_hash, bucket, owner, competition)`. `bucket` is derived from the flags the read path already uses (`offline`, `next_tick_assisted`, `settings_changed`/`restarted`, trust and replay). `competition` is the receipt's competition key for verified rows and empty otherwise.
- The run write path in `src/runs.mjs` upserts the row when it beats the stored best for that key, in the same D1 batch as the `runs_public` write. Deletes, opt-outs and moderation remove or recompute only the affected owner's rows.
- The read selects `runs_board_best` by `(app_id, settings_hash)` ordered as the board ranks, limited to a small multiple of the page (for example 4 × 100 per bucket). It checks receipts only for those rows, so at most a few hundred checks per cold read, mostly served by the existing proof cache.
- If a selected verified row fails its receipt check, the read falls back to the current full scan for that request and logs it. This keeps today's demotion exact whenever tampering reaches the top of a board, and costs nothing otherwise.
- Remaining deviation: a row deep in the board whose receipt fails would no longer be demoted into the self-reported list unless the full scan runs. That needs an explicit decision; the alternative is to run the full scan on a schedule and cache its self-reported bucket.

Ties, opt-out watermarks, moderation blocks and the 100/250 limits stay in the read path unchanged, applied to the candidate rows.

## Verified when

- `measure-league.mjs` shows cold p99 under 10 ms at 2k, 20k and 200k rows with receipts checked for no more than the candidate rows, and warm p50 under 1 ms.
- The existing league oracles (`test/league-generalized.test.mjs`, the tie, moderation, offline and untrusted-exclusion cases) pass unchanged when they read through the candidate table.
- A new oracle compares candidate-table reads with the full scan over randomized boards (audited and verified mixes, ties, opt-outs, deletions), and they agree on every bucket.
- A tampered receipt in the top 100 triggers the full-scan fallback and the row is demoted as today.
