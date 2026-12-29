# Runbook: `pg_receivewal` synchronous archiving and slot-retention guardrails

Follow-up to the research supplement in this directory; closes
developing-today/code#27084 (batch `21513-b276` Track H).
Refs #21513, #18437, #20785.

`pg_receivewal` streams WAL over the replication protocol into an
archive directory for PITR. It never replays WAL. Every guardrail
below follows from that one fact plus the slot-retention behaviour of
the primary.

## 1. `application_name` separation from `synchronous_commit`

Synchronous replication on the primary is selected by matching a
connected standby's `application_name` against
`synchronous_standby_names`. The commit level then decides what the
primary waits for:

| `synchronous_commit` | Primary waits for                           | Safe with `pg_receivewal` matched?                                                                             |
| -------------------- | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `on` (default)       | WAL flushed on the standby                  | Yes -- with `--synchronous`, the receiver reports flush positions.                                             |
| `remote_write`       | WAL written (not flushed) on the standby OS | Yes.                                                                                                           |
| `remote_apply`       | WAL **replayed** on the standby             | **No.** `pg_receivewal` never replays, so the apply confirmation never arrives and commits block indefinitely. |
| `local` / `off`      | Nothing remote                              | Matching is inert.                                                                                             |

Rules:

- Give the archiver its own distinct `application_name` (via the
  connection string, e.g.
  `pg_receivewal -d 'host=... application_name=wal-archiver' ...`) and
  never let that name appear in `synchronous_standby_names` on a
  primary that runs `synchronous_commit = remote_apply` for any
  session. `synchronous_commit` is per-session settable, so audit the
  sessions that raise it, not only `postgresql.conf`.
- Prefer `FIRST`/`ANY` lists that name real standbys explicitly over
  `*`: with `*`, the archiver (or any future replication client) is
  silently eligible to become the synchronous standby.
- Validation query on the primary while the archiver runs:

  ```sql
  SELECT application_name, state, sync_state, sync_priority
  FROM pg_stat_replication;
  -- The archiver row must read sync_state = 'async' (or 'potential'
  -- only when remote_apply is provably unused), never 'sync' under
  -- a remote_apply workload.
  ```

## 2. `--synchronous` flush mode

- Default mode flushes received WAL to disk only when a segment file
  closes; the in-flight `.partial` segment is crash-vulnerable, and
  status feedback to the primary follows `--status-interval`
  (default 10 s).
- `--synchronous` flushes received data to disk immediately and sends
  a status feedback packet regardless of `--status-interval`. It is
  **required** whenever the receiver is expected to act as a
  synchronous standby (`synchronous_commit = on` with the archiver
  matched): without it, commit latency on the primary is bounded
  below by segment-close or status-interval timing, and a crash of
  the archiver host loses WAL the primary believed was flushed.
- Cost: an fsync per received chunk. On fast WAL generation this can
  make the archiver the commit bottleneck; size the archive volume
  for fsync latency, and if that is unacceptable, do not match the
  archiver synchronously at all -- run it async and accept the RPO of
  the last closed segment plus partial-segment loss.
- `--synchronous` does not change the `remote_apply` prohibition
  above: flushing is not replaying.

## 3. Slot retention: `max_slot_wal_keep_size` monitoring

Bind the archiver to a physical replication slot (`--slot=<name>`,
created once with `--create-slot`) so the primary retains WAL the
archiver has not yet streamed. The failure mode flips: a stalled or
dead archiver now fills `pg_wal` on the primary.

- Set `max_slot_wal_keep_size` to a finite value sized from the
  primary's WAL volume headroom. When retained WAL exceeds it, the
  primary invalidates the slot (`wal_status = 'lost'`) instead of
  filling the disk -- the archiver then cannot resume from the slot
  and PITR continuity from that archive is broken until a new base
  backup. That trade (primary availability over archive continuity)
  must be a decision, not a surprise: `-1` (unlimited, the default)
  chooses the opposite.
- Monitor, with alerting on transitions rather than only thresholds:

  ```sql
  SELECT slot_name, active, wal_status,
         pg_wal_lsn_diff(pg_current_wal_lsn(), restart_lsn) AS retained_bytes,
         safe_wal_size
  FROM pg_replication_slots
  WHERE slot_type = 'physical';
  ```

  - `wal_status`: `reserved` (healthy) -> `extended` (retaining past
    `wal_keep_size`, still safe) -> `unreserved` (some required WAL
    already removed; slot unusable for its consumer) -> `lost`
    (invalidated by `max_slot_wal_keep_size`).
  - `safe_wal_size`: bytes that can still be written before the slot
    is at risk; alert when it falls below one hour of peak WAL
    generation, and page on any `unreserved`/`lost` transition or on
    `active = false` for the archiver slot beyond a few minutes.
  - `retained_bytes` trending up while `active = true` means the
    archiver is connected but falling behind (archive volume or
    network bound), which `active` alone hides.

- On PostgreSQL 18+, also consider `idle_replication_slot_timeout`
  so a slot whose consumer vanished is eventually dropped rather
  than retained against forever; pair it with the alerting above so
  the drop is noticed.

## 4. Recovery from a lost slot

1. Do not restart the archiver against the invalidated slot expecting
   continuity; the WAL gap is real.
2. Take a fresh base backup, create a new slot, restart
   `pg_receivewal` against it, and mark the archive's PITR window as
   starting at the new backup. The old archive remains usable only
   up to the gap.
3. Record which guardrail fired (disk-full protection vs. consumer
   stall) before resizing `max_slot_wal_keep_size`; raising it
   without fixing the stall only moves the failure to the primary's
   disk.

## Sources

- PostgreSQL documentation: `pg_receivewal`
  (https://www.postgresql.org/docs/current/app-pgreceivewal.html),
  `synchronous_commit` / `synchronous_standby_names`
  (https://www.postgresql.org/docs/current/runtime-config-replication.html),
  `pg_replication_slots`
  (https://www.postgresql.org/docs/current/view-pg-replication-slots.html).
- Supplement in this directory (`README.md`), batch `21513-b276`
  Track H.
