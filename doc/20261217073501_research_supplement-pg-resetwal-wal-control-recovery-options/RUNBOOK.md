# Runbook: `pg_resetwal` dry-run and mandatory dump/reload guardrails

Follow-up to the research supplement in this directory; closes
developing-today/code#27185 (batch `21513-b288` Track H).
Refs #21513, #18437, #20785.

`pg_resetwal` clears the WAL and optionally resets `pg_control`
metadata when corruption prevents PostgreSQL from starting. It is a
last-resort salvage tool: after it runs, the cluster's transactional
consistency is no longer guaranteed, and the only supported path back
to a trustworthy cluster is dump-and-reload. This runbook is the
operator procedure; the supplement in this directory carries the
flag-level reference.

## 0. Before anything: prove it is necessary

- Confirm the server actually cannot start, and capture the exact
  startup failure. WAL/`pg_control` corruption that blocks startup is
  the indication; a cluster that starts, however degraded, is
  recovered by dump from the running server, not by `pg_resetwal`.
- Exhaust non-destructive options first: restore from backup + WAL
  archive replay to a point before the corruption, if a backup chain
  exists. `pg_resetwal` salvages data; it does not restore
  consistency, and it destroys the WAL needed for PITR past the reset
  point.
- Take a filesystem-level copy of the whole data directory before
  running anything. Every step below is then repeatable from the copy
  if a parameter choice turns out wrong.

## 1. Dry-run first: `-n` before `-f`, always

```sh
pg_resetwal -n -D /path/to/datadir
```

- `-n` / `--dry-run` prints the values reconstructed from `pg_control`
  alongside the values that would be written, and modifies nothing.
  Read the whole output: checkpoint location, oldest/next transaction
  IDs, multixact counters, WAL segment size. Values that are wildly
  implausible (XIDs near wraparound, segment size differing from the
  cluster's known configuration) mean `pg_control` itself is damaged
  and the defaults cannot be trusted -- derive overrides from the
  on-disk evidence (supplement section 2: `pg_xact` / `pg_multixact`
  filename arithmetic) and re-run `-n` with them until the printed
  result is sane.
- `-f` / `--force` is required when the server did not shut down
  cleanly or valid `pg_control` state cannot be determined. It is a
  statement that the operator accepts the reconstructed state, not a
  retry knob: never add `-f` merely because the non-force run
  refused, without the `-n` output having been reviewed.
- There is no `PGDATA` fallback, by design: `-D` must name the data
  directory explicitly. Confirm the path character-for-character
  against the cluster inventory before the real run -- the dry-run
  output naming the wrong cluster's counters is the last cheap chance
  to notice.

## 2. Stale-lock verification

`pg_resetwal` refuses to run while a server lock file exists in the
data directory. A lock file after a crash may be stale, but removing
it while a server is alive corrupts a running cluster.

1. Verify no `postgres` process for this data directory exists
   (process list matched on the `-D` path, not just the binary name --
   other clusters on the host are expected and must not be touched).
2. Verify nothing is listening on the cluster's port/socket.
3. Only then remove the stale lock file (`postmaster.pid`), and record
   that it was stale, with the evidence from steps 1-2, in the
   incident notes.

## 3. Abort conditions

Stop and return to backup-restore planning if any of these hold:

- The `-n` output cannot be made sane with defensible overrides.
- The data directory copy in section 0 could not be taken.
- The binary's major version differs from the cluster's (the tool
  works only with same-major-version servers).
- A live server process for this data directory is found in section 2.

## 4. After the reset: dump immediately, modify nothing

1. Start the server on the reset cluster, ideally with client access
   restricted to the operator (local socket / `pg_hba.conf` lockdown)
   so no application writes land.
2. **Do not run data-modifying operations.** Latent corruption may be
   present in pages the reset did not touch; writes can propagate it
   and can also fail partway, complicating the dump. Read-only
   inspection to scope damage is fine.
3. Dump everything:

   ```sh
   pg_dumpall -h <socket-dir> -p <port> > salvage-dump.sql
   ```

   `pg_dumpall` (not per-database `pg_dump`) so roles, tablespaces,
   and cluster-global objects are captured. If the dump errors on a
   corrupt relation, dump around it (exclude the damaged object,
   record the exclusion) rather than abandoning the salvage; a
   partial dump with a known exclusion list beats none.

4. `initdb` a clean cluster (same major version; matching
   `--wal-segsize` / char-signedness choices if the salvage changed
   them) and reload the dump there. Verify: row counts on critical
   tables against any external record, constraint validation, and
   application smoke checks, before cutting traffic over.
5. The reset cluster is never returned to service. Retire it once the
   reload is verified; keep the section-0 copy and the dump until the
   incident review closes.

## 5. Record

Close the incident with: the startup failure that justified the reset,
the reviewed `-n` output, any overrides and their derivation, the
stale-lock evidence, dump exclusions if any, and reload verification
results. Divergence between this runbook and the upstream
documentation for the deployed major version is recorded on the
issue, per the acceptance criteria.

## Sources

- PostgreSQL documentation: `pg_resetwal`
  (https://www.postgresql.org/docs/current/app-pgresetwal.html).
- Supplement in this directory (`README.md`), batch `21513-b288`
  Track H.
