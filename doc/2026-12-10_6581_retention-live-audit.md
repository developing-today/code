# #6581 live retention measurement

Date: 2026-12-10 11:37 UTC. Lane: `agent-next-23-local`. This is a
read-only snapshot of the active Turso databases. It records live table
state; it does not run an export, prune, restore, or cutover.

## CI hot rows

Command:

```sh
turso db shell fleet-platform "SELECT COUNT(*) AS total, MIN(received_at) AS oldest, MAX(received_at) AS newest, SUM(received_at < datetime('now','-90 days')) AS older_than_90d, COUNT(DISTINCT date(received_at)) AS active_days FROM ci_events"
```

Observed at `2026-12-10T11:37:47Z`:

|   Rows | Oldest received                  | Newest received      | Older than 90 days | Distinct dates |
| -----: | -------------------------------- | -------------------- | -----------------: | -------------: |
| 46,761 | 2026-10-30T18:47:43.959762+00:00 | 2026-11-26T22:50:49Z |                  0 |             28 |

The stored rows are within 90 days, but cover only 28 dates and end on
November 26. This does not establish 90-day hot-window coverage, continuous
ingest, or a cold export for rows outside the hot window.

## Mirror export state

Command:

```sh
turso db shell fleet-mirror "SELECT COUNT(*) AS tables, MIN(last_run_at) AS oldest_run, MAX(last_run_at) AS newest_run, SUM(last_status='ok') AS ok_tables, SUM(last_status!='ok') AS non_ok_tables FROM agent_mirror_export_state"
```

Observed:

| Export-state rows | Oldest run                       | Newest run                       | `ok` rows | Non-`ok` rows |
| ----------------: | -------------------------------- | -------------------------------- | --------: | ------------: |
|                22 | 2026-11-06T12:23:10.595214+00:00 | 2026-11-07T04:07:12.425729+00:00 |        22 |             0 |

The latest export-state run is more than a month old. This does not establish
mirror backup-of-record routing or that mirror exports were current at
cutover. The separate December cold archive and its integrity result recorded
in the issue comment on December 10 are backup-file evidence; they do not
refresh these export-state rows or prove mirror restore coverage.

## Scope and disposition

All queries above were `SELECT` or `PRAGMA` reads. No production writes,
export, prune, or restore was run. The measurements do not complete either
remaining operational acceptance criterion on #6581. The issue remains open;
next evidence must show an actually maintained 90-day `ci_events` window and
current mirror export plus a dated cold backup and isolated restore, tied to
the cutover routing.
