# Personal Calendar recurrence oracle

This test-only package drives the actual Calendar app through its public
`init/update/view` interface. Five fixed daily cases enumerate each day in
January and count a matching day before testing its exception. Additional
fixtures pin inclusive UNTIL and the leap-year century boundary with COUNT
and EXDATE. They use synthetic UTC events, no alarms or host permissions.

This exercises the app's richer rule set, not the separate
`id-calendar-recurrence` package's narrower public Rule type. It neither
changes app assets nor verifies physical or deployed calendar surfaces.

```sh
cd pkgs/id
roc test scripts/roc-fixtures/calendar-app/package.roc
```
