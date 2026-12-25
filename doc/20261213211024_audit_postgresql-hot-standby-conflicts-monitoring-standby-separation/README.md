# Audit — PostgreSQL Hot Standby Conflicts: Monitoring Alerts and Standby Separation

Issue: developing-today/code#25212 · Source: batch 21513-b126, Track H (H163–H165) follow-up; supplement `research-supplement-postgresql-hot-standby-conflicts-feedback-separation-21513-b126-v1` · Refs #21513, #18437, #20785

## Purpose

On a hot standby, replay of WAL records can conflict with running read
queries: vacuum cleanup records can remove tuples a standby query still
needs, buffer pins can block replay, snapshots and locks taken on the
primary can invalidate standby state. PostgreSQL resolves each conflict by
either waiting (up to `max_standby_streaming_delay` /
`max_standby_archive_delay`) or cancelling the standby query / disconnecting
the session. Every such cancellation is a user-visible failure on the read
path, and a rising conflict rate is the earliest signal that a standby's
workload no longer fits its role. This audit defines (1) the monitoring and
alerts on `pg_stat_database_conflicts` that make conflicts visible before
they become an incident pattern, and (2) the standby-separation policy —
HA failover standbys vs analytics standbys — with `hot_standby_feedback`
and bounded `statement_timeout` set per role.

## Monitoring: `pg_stat_database_conflicts`

Collect, per standby and per database, at ≤ 1-minute resolution:

| Column              | Conflict cause                       | Typical driver                              |
| ------------------- | ------------------------------------ | ------------------------------------------- |
| `confl_tablespace`  | dropped tablespace                   | DDL on primary                              |
| `confl_lock`        | lock replay vs standby query lock    | DDL / `ACCESS EXCLUSIVE` on primary         |
| `confl_snapshot`    | snapshot too old (cleanup records)   | vacuum on hot tables + long standby queries |
| `confl_bufferpin`   | buffer pin blocks replay             | long cursor / pinned buffers                |
| `confl_deadlock`    | replay deadlock with standby session | rare; investigate immediately               |
| `conflicts` (total) | sum of the above                     | —                                           |

Alert rules:

- **A1 (page):** any `confl_deadlock` increment, or total conflicts on an
  **HA failover standby** > 0 in 5 minutes — an HA standby must be a clean
  promotion target; conflicts there mean its read workload is interfering
  with the role it exists for.
- **A2 (ticket):** `confl_snapshot` rate on an analytics standby above its
  7-day baseline by 3× over 1 hour — the signature of a new long-running
  analytics query colliding with primary vacuum.
- **A3 (ticket):** any conflict class that was zero for 30 days increments —
  a new conflict _kind_ is a change signal even at low volume.
- **A4 (dashboard):** plot conflicts alongside replay lag
  (`pg_stat_replication.replay_lag` on the primary /
  `pg_last_xact_replay_timestamp()` delay on the standby): conflicts that
  rise _with_ lag point at delay settings; conflicts at flat lag point at
  workload.

Reset awareness: counters are cumulative since stats reset; alert on
**rate of change** (delta between scrapes), never on absolute values, and
annotate dashboards with stats-reset and failover events.

## Standby separation policy

Two roles, never mixed on one instance:

### HA failover standby

- Purpose: promotion target. Replication lag minimised; read queries, if
  allowed at all, are short operational checks only.
- `hot_standby_feedback = off` (default posture): feedback from a failover
  standby must not be able to hold back vacuum on the primary — the
  primary's health outranks a standby reader.
- `max_standby_streaming_delay` short (e.g. 5–10 s): replay wins quickly;
  a cancelled check query is acceptable, a delayed failover is not.
- `statement_timeout` for any read role: ≤ the streaming delay budget.

### Analytics standby

- Purpose: reporting / ad-hoc reads isolated from the primary.
- `hot_standby_feedback = on`: the standby reports its oldest xmin back so
  the primary's vacuum does not remove tuples its long queries still need.
  **Cost, stated plainly:** feedback can hold back vacuum on the primary and
  cause table bloat there — this is exactly why it belongs only on the
  analytics role, and why primary-side bloat monitoring
  (`pg_stat_user_tables.n_dead_tup` growth on hot tables) must watch the
  tables analytics queries touch.
- Bounded `statement_timeout` is mandatory for every analytics role
  (e.g. 15–30 min by role): feedback is not a licence for unbounded
  queries — a query older than its bound is cancelled by timeout before it
  becomes a multi-hour vacuum blockade, and the bound is the documented
  contract analytics users plan against.
- `max_standby_streaming_delay` longer (minutes, aligned under the
  `statement_timeout` bound): queries get room to finish, but replay —
  and therefore data freshness — has a hard ceiling.
- If conflict alerts (A2) fire persistently for a workload, the remedy
  ladder is: shorten the offending query class → move it to a snapshot /
  logical replica → only then consider raising delays. Raising delays
  first converts a query problem into a freshness and failover problem.

## Audit checklist

- [ ] Every standby is labelled with exactly one role (HA / analytics) in
      inventory; unlabelled standbys fail the audit.
- [ ] `pg_stat_database_conflicts` scraped per database on every standby;
      A1–A4 alerts deployed and test-fired.
- [ ] HA standbys: `hot_standby_feedback = off`, streaming delay ≤ 10 s,
      verified from `pg_settings` on the standby, not from config files
      alone.
- [ ] Analytics standbys: `hot_standby_feedback = on`, every login role
      has a bounded `statement_timeout` (`pg_roles.rolconfig` /
      `ALTER ROLE … SET`), streaming delay < the smallest role timeout.
- [ ] Primary-side bloat watch exists for tables under analytics feedback.
- [ ] One game-day or staging observation: a long analytics query during
      primary vacuum produces either zero conflicts (feedback working) or
      a bounded, alerted cancellation — never a silent one.

## References

- PostgreSQL documentation: "Handling Query Conflicts" (Hot Standby),
  `pg_stat_database_conflicts`, `hot_standby_feedback`,
  `max_standby_streaming_delay`
- Supplement: `research-supplement-postgresql-hot-standby-conflicts-feedback-separation-21513-b126-v1`
