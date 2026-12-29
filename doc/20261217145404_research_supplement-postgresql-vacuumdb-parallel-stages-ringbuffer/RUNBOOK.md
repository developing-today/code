# Runbook -- PostgreSQL `vacuumdb` maintenance checks (#27323)

Companion to the research supplement in this directory
(`README.md`, batch 21513-b303 Track H). This runbook turns the
supplement's three named checks into standing maintenance rules for
any PostgreSQL cluster operated from this repo:

1. routine maintenance always passes `--skip-locked`;
2. `--buffer-usage-limit` is set explicitly whenever `-j` parallelism
   is used;
3. `--analyze-in-stages` is reserved for post-upgrade / post-restore
   clusters and never runs against a cluster with warm statistics.

## Scope and divergence

Code search on 2026-12-24 found no `vacuumdb` invocation anywhere in
`developing-today/code` outside research supplements (this one and
the pg_upgrade supplement). There is no scheduled maintenance job to
retrofit; these rules bind the first job, script, or operator
procedure that introduces one. A PR adding a `vacuumdb` call that
violates a rule below must either fix the call or record the
exception next to it, citing this runbook.

## Rule 1 -- `--skip-locked` on every routine run

`VACUUM` takes a `SHARE UPDATE EXCLUSIVE` lock per relation. Without
`--skip-locked`, a maintenance run queues behind any long-running
DDL or `ACCESS EXCLUSIVE` holder, and every later lock request on
that relation queues behind the maintenance run in turn -- a lock
pileup caused by the job meant to keep the cluster healthy.

- Scheduled / cron / timer-driven `vacuumdb` MUST pass
  `--skip-locked`. Relations that cannot be locked immediately are
  skipped and picked up by the next run; that is the intended
  trade.
- Skipped relations must be visible, not silent: capture stderr,
  and alert if the same relation is skipped on three consecutive
  runs (it is probably pinned by a forgotten transaction or a
  prepared transaction; check `pg_stat_activity` and
  `pg_prepared_xacts` before forcing anything).
- Manual, operator-attended runs MAY omit `--skip-locked` when the
  point is to guarantee a specific relation is vacuumed now (for
  example wraparound pressure on one table). Say so in the shell
  history / incident notes; do not bake the omission into a script.

## Rule 2 -- `--buffer-usage-limit` whenever `-j` is used

`-j njobs` opens `njobs` concurrent connections. Each vacuum worker
uses a Buffer Access Strategy ring; without an explicit
`--buffer-usage-limit`, the aggregate ring footprint scales with
`njobs` and can evict the hot working set from shared buffers on a
production primary, turning a maintenance window into a cache-cold
latency incident.

- Any invocation with `-j` greater than 1 MUST also pass
  `--buffer-usage-limit` with an explicit size. No bare `-j`.
- Size the limit as a budget, not per-worker generosity: start from
  the fraction of `shared_buffers` maintenance may churn (a sane
  default is 1/16 of `shared_buffers` in aggregate) and divide by
  `njobs` if the server version applies the limit per worker;
  record the arithmetic in a comment beside the command so the next
  operator can re-derive it after a `shared_buffers` change.
- Raising `--buffer-usage-limit` to speed maintenance up is allowed
  only on replicas or in a declared maintenance window, never as a
  silent default on the primary.
- Pair `-j` with cost-based vacuum delay awareness: parallel vacuum
  multiplies I/O; if `vacuum_cost_limit` / `vacuum_cost_delay` are
  tuned for single-threaded autovacuum, re-check them before
  scheduling parallel manual runs.

## Rule 3 -- `--analyze-in-stages` is post-upgrade/restore only

`--analyze-in-stages` runs `ANALYZE` only, in stages of increasing
statistics target, so a cluster with no statistics gets usable
plans fast and refines them. On a cluster that already has good
statistics, the early low-target stages transiently _replace_ good
histograms with coarse ones and can regress plans until the final
stage completes.

- Permitted: immediately after `pg_upgrade`, after a logical
  restore (`pg_restore` / `pg_dump` reload), or after any event
  that leaves `pg_statistic` empty or known-stale.
- Forbidden: routine maintenance, "just in case" refreshes, and
  performance firefighting on a warm cluster. Use plain
  `vacuumdb --analyze-only` (or targeted `ANALYZE`) there.
- Canonical post-upgrade form:
  `vacuumdb --all --analyze-in-stages -j <n> --buffer-usage-limit <size>`
  and, when running as superuser, add `--missing-stats-only` so
  relations that already carry statistics are left alone.
  `--missing-stats-only` needs `SELECT` on `pg_statistic` and
  `pg_statistic_ext_data`; if the maintenance role cannot read
  them, run as superuser for this step rather than dropping the
  flag silently.
- The staged run is not finished when the command exits: spot-check
  `pg_stats` coverage for the largest tables and confirm no
  relation still lacks statistics before declaring the upgrade
  complete.

## Checks before scheduling any vacuumdb job

- [ ] `--skip-locked` present; skipped-relation output captured and
      alerted on repetition.
- [ ] If `-j` > 1: `--buffer-usage-limit` present with the sizing
      arithmetic in a comment.
- [ ] No `--analyze-in-stages` outside a post-upgrade/restore
      procedure.
- [ ] `--dry-run` output reviewed once by a human before the job is
      enabled (it prints the exact SQL that will run).
- [ ] Role used by the job can vacuum/analyze every in-scope
      relation; partial-privilege runs skip silently otherwise.
- [ ] Runtime budget set: a maintenance run that overruns its
      window should be visible in monitoring, not discovered via
      lock waits the next morning.

Refs #27323, #21513, #18437, #20785.
