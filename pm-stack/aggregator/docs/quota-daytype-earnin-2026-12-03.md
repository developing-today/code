# C4.3 day-type earn-in: first live comparison (2026-12-03)

Refs #13259 criterion 3. Produced by `bun run earnin:daytype-adjustments` against the laptop's
live store (22,283 snapshot records, 392 shadow lines recorded since 2026-11-24), as of
2026-12-03T23:15:45Z.

**Verdict: neither adjustment earns promotion.** The published forecast stays unadjusted.

| adjustment | paired records | paired TPs | precision (unadj → adj) | recall (unadj → adj) | median / p90 abs wall error on paired TPs, min (unadj → adj) | verdict       |
| ---------- | -------------- | ---------- | ----------------------- | -------------------- | ------------------------------------------------------------ | ------------- |
| day_type   | 269            | 58         | 21.6% → 21.6%           | 100.0% → 100.0%      | 194.6 / 446.4 → 199.3 / 451.3                                | does_not_beat |
| spike_day  | 0              | 0          | —                       | —                    | —                                                            | insufficient  |

- **day_type:** the adjusted wall is slightly _worse_ (median |error| 199.3 min vs 194.6 min over
  58 paired true positives), with identical precision and recall, so it does not beat the
  unadjusted projection.
- **spike_day:** no shadow record carried a spike-day adjustment yet, so there is nothing to
  compare. It stays in shadow until at least 5 paired true positives exist.
- 121 records were skipped because their period had not reset yet, and 2 were issued after the
  newest snapshot; none were skipped for missing data.

## How it is scored

Each shadow record is matched to the earliest-resetting period of its pool and window that had
started by issuance. The realized wall is the first snapshot at or over 100% before that reset.
A projection counts as predicting a wall when its wall time is before the reset; that gives a
TP/FP/FN/TN outcome per variant. Wall error is projected minus realized, on true positives
only. An adjustment "beats" only with at least 5 paired TPs, a strictly lower median absolute
error, and precision and recall no worse than unadjusted (`src/quota-daytype-earnin.ts`).

## Rerun

```
bun run earnin:daytype-adjustments -- \
  --store-dir ~/.local/state/pm-aggregator/snapshots \
  --shadow ~/.local/state/pm-aggregator/quota-daytype-shadow.jsonl \
  --report-out /tmp/earnin.md
```
