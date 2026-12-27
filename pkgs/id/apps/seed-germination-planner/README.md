# Seed Germination Planner

A pure Roc utility that plans indoor sowing from the last-frost date and estimates the expected seedling count from the packet's current viability.

## Command

```text
plan LAST-FROST WEEKS GERMINATION-DAYS MATURITY-DAYS SEEDS VIABILITY-PERCENT SEED-AGE-YEARS
```

Worked example:

```text
plan 2026-04-15 8 7 65 50 85 2
```

The planner reports an indoor sow date of **2026-02-18**, expected germination on **2026-02-25**, and approximate maturity on **2026-06-19**. Fifty seeds at 85% current viability round to **43 expected seedlings**. Viability is entered as the gardener's current packet estimate; seed age is recorded with the plan because longevity varies by species and storage conditions.

Dates use the proleptic Gregorian calendar. Input is validated; malformed dates and out-of-range values leave the last valid plan unchanged. Snapshot/restore uses the same canonical `plan` command.
