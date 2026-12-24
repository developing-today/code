# Runbook: converting a physical standby with `pg_createsubscriber`

Operational procedure for issue #26946. Background and protocol detail live in
the [research supplement](./README.md) in this directory; this runbook is the
step-by-step version an operator follows. It makes no production change by
itself — every command below is run deliberately, in a maintenance window, by
the operator who owns the clusters involved.

Primary source: PostgreSQL documentation, `pg_createsubscriber`
<https://www.postgresql.org/docs/18/app-pgcreatesubscriber.html> (the tool was
introduced in PostgreSQL 17; `--all`/`--clean` behaviour described here is the
18 documentation — confirm the options against the version you are running
with `pg_createsubscriber --help` before starting).

## 0. Preconditions and baseline

Do not start until all of these hold:

- [ ] The target is a physical streaming standby of the source, is caught up
      (replay lag near zero), and can be sacrificed: once it promotes during
      conversion it can no longer resume physical streaming from the old
      primary. Take a filesystem snapshot or confirm a rebuild path
      (`pg_basebackup`) before proceeding.
- [ ] Source: not in recovery, `wal_level = logical`,
      `max_replication_slots` and `max_wal_senders` each at least
      _(databases to convert) + (existing slots / WAL senders)_.
- [ ] Target: `max_replication_slots` and `max_logical_replication_workers`
      each at least the number of databases to convert.
- [ ] Record the baseline on the source, so post-failure cleanup can tell
      objects this run created from pre-existing ones:

      ```sql
      SELECT slot_name, database, active, restart_lsn, wal_status
        FROM pg_replication_slots ORDER BY slot_name;
      -- per database to convert:
      SELECT pubname FROM pg_publication ORDER BY pubname;
      ```

- [ ] Decide the object naming up front. With no `--publication`,
      `--replication-slot`, or `--subscription`, generated names follow
      `pg_createsubscriber_%u_%x` (database OID + random hex). If you reuse an
      existing publication via `--publication`, write its name down as
      _pre-existing — never drop it in cleanup_. `--publication` cannot be
      combined with `--all`.
- [ ] If you plan `--clean=publications`, first `pg_dump` the publication
      definitions: the objects selected for dropping are logged (including in
      `--dry-run`) but there is no opportunity to stop the drop.

## 1. `--dry-run` first, always

Run the exact command you intend to run for real, plus `--dry-run` (`-n`),
with the same `--database`/`--all`, `--pgdata`, `--publisher-server`, and
naming options:

```sh
pg_createsubscriber --dry-run \
  --database=<dbname> \
  --pgdata=<target-data-directory> \
  --publisher-server='<source connection string>' \
  --recovery-timeout=<seconds, sized in step 2>
```

`--dry-run` does everything except actually modifying the target directory.
That is **not** the same as "touches nothing": it still connects to the source
and exercises the prerequisite checks, and it logs the objects `--clean`
would drop. So:

- [ ] Run it inside the maintenance window, not against a busy primary
      unannounced.
- [ ] Save the full output; it is the record of what the real run will create
      and drop.
- [ ] Afterwards, re-run the baseline queries from step 0 and confirm no new
      `pg_createsubscriber_*` slot or publication was left behind. If one
      was, treat it with the cleanup procedure in step 4 before going further.
- [ ] Fix every prerequisite failure the dry run reports and re-run it clean
      before the real conversion. A dry run that only _mostly_ passes is a
      stop, not a warning.

## 2. Sizing `--recovery-timeout`

`--recovery-timeout` (`-t`) bounds how long the tool waits for the target to
finish recovery to the cutover LSN and promote. **The upstream default is
`0`, which disables the timeout** — an unbounded wait. Always pass an
explicit finite value.

Size it from the replay work the target must do, not from a round number:

1. Estimate the WAL the target must replay between its current replay LSN and
   the cutover point. On the source, for the target's connection:

   ```sql
   SELECT application_name, state, replay_lag,
          pg_wal_lsn_diff(pg_current_wal_lsn(), replay_lsn) AS replay_bytes_behind
     FROM pg_stat_replication;
   ```

   Note the cutover LSN is only fixed when the tool creates the last logical
   slot, so add the WAL the source will generate during the run itself.

2. Divide by the target's observed replay rate (bytes/sec under load, from
   your monitoring or a rehearsal on a clone — not the idle rate).
3. Add promotion and subscription-creation time, then multiply the total by
   2–3 for headroom.
4. Cap the result at the maintenance window. If the sized value exceeds the
   window, the correct move is to shrink replay lag first (let the standby
   catch up, reduce source write load, or reschedule) — not to raise the
   timeout past the window or set it to `0`.

Worked shape: 30 GiB behind at a sustained 100 MiB/s replay rate is ~5
minutes of replay; with promotion overhead and 3x headroom, pass
`--recovery-timeout=1200` (20 minutes) and staff the window accordingly.

If the timeout expires, the run has failed — go to step 4. Do not simply
re-run with a bigger timeout until you know whether the target promoted.

## 3. The real run and verification

- [ ] Stop client traffic expectations for the target: during conversion the
      tool starts the target on a non-default port (50432 unless
      `--subscriber-port` says otherwise) precisely to avoid unintended
      client connections. Keep it that way.
- [ ] Run the command from step 1 without `--dry-run`, capturing full output
      and exit status.
- [ ] Verify on the target: it has promoted (no longer in recovery), and one
      subscription exists per converted database, created with
      `copy_data = false` against the pre-created slot:

      ```sql
      SELECT subname, subenabled FROM pg_subscription;
      SELECT subname, received_lsn, latest_end_lsn, latest_end_time
        FROM pg_stat_subscription;
      ```

- [ ] Verify on the source: the `pg_createsubscriber_*` slots (or your named
      slots) are now `active = true` with `restart_lsn` advancing, and
      logical lag is draining to the same steady state you would accept from
      any logical replica.
- [ ] Confirm row-level sanity on a canary table (a known recent write on the
      source appears on the target) before declaring the conversion done.
- [ ] Record the final slot/publication/subscription names, the timeout used,
      and the observed lag in the change record.

## 4. Post-failure cleanup of `pg_createsubscriber_*` objects

First determine **where** the run failed; the two cases are different:

- **Failed before promotion:** the target data directory is still a standby.
  Upstream behaviour is that objects created on the source (publications,
  replication slots) are removed when the tool fails — _unless_ the target
  cannot reconnect to the source, in which case a warning names the objects
  left behind. Trust the warning, then verify.
- **Failed after promotion:** the target data directory is, per upstream,
  likely not in a recoverable state. Do not try to resume physical streaming
  from it; rebuild the standby (snapshot restore or `pg_basebackup`) if you
  still need one. Source-side cleanup below still applies.

Cleanup procedure on the source:

1. List what exists now and diff it against the step 0 baseline:

   ```sql
   SELECT slot_name, database, active, restart_lsn, wal_status,
          pg_wal_lsn_diff(pg_current_wal_lsn(), restart_lsn) AS retained_bytes
     FROM pg_replication_slots
    WHERE slot_name LIKE 'pg\_createsubscriber\_%'
    ORDER BY slot_name;
   ```

   An inactive leftover slot retains WAL from its `restart_lsn` — the
   `retained_bytes` column is how fast it is filling the primary's disk.
   This is the urgent part of cleanup; do it before anything else.

2. Drop a slot only when **all** of these hold: it matches the
   `pg_createsubscriber_*` pattern (or the explicit `--replication-slot` name
   you chose), it was not in the baseline, it is named in the tool's warning
   or was created during the failed run's window, and `active = false`.
   Never drop an active slot, a baseline slot, or a slot you cannot attribute
   to the failed run.

   ```sql
   SELECT pg_drop_replication_slot('<slot_name>');
   ```

3. Publications: in each affected database, drop only publications the failed
   run created (generated `pg_createsubscriber_*` names not in the baseline):

   ```sql
   SELECT pubname FROM pg_publication
    WHERE pubname LIKE 'pg\_createsubscriber\_%';
   DROP PUBLICATION <pubname>;  -- only if created by the failed run
   ```

   A publication you supplied via `--publication` pre-existed the run and
   must not be dropped.

4. Re-run the baseline queries and confirm the source is back to its pre-run
   object set (or, after a successful retry, to exactly the intended set).
   Confirm `retained_bytes` pressure is gone and primary WAL archiving /
   disk headroom is back to normal.
5. Record on the change record: where the run failed (before/after
   promotion), which objects were left, which were dropped, and the final
   verified state. Only then decide whether to retry, and if so, re-run from
   step 1 (`--dry-run`) — a retry after a partial failure is a new run, not a
   continuation.

## Disposition

Documentation only; no production change is made by this runbook or by issue
#26946. Any actual conversion is a separate, operator-owned change that
follows this procedure.
