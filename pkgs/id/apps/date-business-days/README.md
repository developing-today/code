# Date Difference & Business-Day Calculator

Work out the days and business days between two dates, or the date a number of business days before or after a given date. Business days are Monday to Friday, excluding any holidays you add.

## Commands

- `diff 2026-12-01 2026-12-15` — 14 days and 10 business days between the two dates (the start date itself is not counted; the end date is).
- `add 2026-12-11 5` — 5 business days after Friday 2026-12-11 is Friday 2026-12-18. Use a negative count to go backwards: `add 2026-12-18 -5` is 2026-12-11.
- `adddays 2026-12-11 5` — plain calendar days instead: 2026-12-16.
- `holiday 2026-12-25` — save a holiday; saved holidays are skipped by `diff` business counts and by `add`, and are kept in the snapshot.

Dates are ISO `YYYY-MM-DD` with years from 1900 to 2200, validated against the real calendar (including leap years). Counts for `add`/`adddays` run from -3650 to 3650. Invalid entries are a typed panel error and leave the previous result and holidays intact.

## Hosts and checks

Use `example` to try the worked example and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the holidays and the last calculation in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
