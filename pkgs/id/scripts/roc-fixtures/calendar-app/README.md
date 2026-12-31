# Personal Calendar recurrence oracle

This test-only package (`package.roc`, importing
`../../../apps/cal-personal/core/main.roc` under alias `calendar`) drives the
actual Calendar app through `App.program.init`, `App.program.update`,
`App.program.wants` (asserting `"{}"` on each daily case), and
`App.stdio_program.view`. Five fixed daily cases in `2028-01`
(`daily_case(1, 1, 5, 3)`, `(3, 2, 4, 3)`, `(2, 3, 5, 7)`, `(24, 4, 7, 28)`,
and `(26, 2, 2, 28)`) enumerate each day in January and charge every matching
occurrence to `COUNT` before applying its `skip` (`EXDATE`) exception. Two
additional fixtures pin inclusive `UNTIL` (`2028-01-01`, every 3 days until
`2028-01-10`, skipping `2028-01-04` -> `["2028-01-01", "2028-01-07", "2028-01-10"]`)
and the leap-year century boundary (`allday 2096-02-29`, yearly `count 2`,
skipping `2096-02-29` -> empty in `2096-02`, `2100-02`, and `2108-02`, and
`["2104-02-29"]` in `2104-02`). They use synthetic UTC events, no alarms or
host permissions.

This exercises the app's richer rule set, not the separate
`id-calendar-recurrence` package's narrower public Rule type. It neither
changes app assets nor verifies physical or deployed calendar surfaces.

```sh
cd pkgs/id
nix develop . --command roc test scripts/roc-fixtures/calendar-app/package.roc
```

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences (`95` scheduled workflows across `188` workflow files on `main`).
- [ID CI Check Workflow](../../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks (daily cron `41 8 * * *` / `08:41 UTC` plus `workflow_dispatch`, job timeouts `5`–`60` min).
- [Patch Series Exchange Contract](../../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
