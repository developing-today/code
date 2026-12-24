# Runbook: pg_upgrade Transfer Modes and PostgreSQL 18 Statistics Transfer

Follow-up to issue #27198, beside the pg_upgrade supplement in this
directory. Divergence check 2026-12-24: code search found no
pg_upgrade invocation in this repo outside supplements, so these
rules bind the first major-version upgrade job. They assume a
backed-up cluster and a maintenance window; pg_upgrade is not an
online upgrade.

## 1. Choose the transfer mode deliberately

The mode decides speed, disk cost, and whether rollback to the old
cluster remains possible. Record the choice and the reason in the
upgrade ticket before running anything.

- --clone: first choice where supported (Linux 4.5+ on Btrfs or
  reflink-enabled XFS; macOS APFS). Reflinks are near-instant and
  copy-on-write, so the old cluster stays intact and startable:
  rollback remains a real option until cutover is proven. It errors
  on unsupported filesystems rather than silently falling back --
  treat that error as information, not an obstacle to route around
  without re-deciding.
- --swap (PostgreSQL 18+, upgrading from PostgreSQL 10+): fastest
  on clusters with many relations, because it moves data directories
  and swaps in new system catalogs instead of per-file work. The
  old cluster is unusable afterward. --swap therefore requires a
  verified, restorable backup taken before the window, and the
  ticket must name the restore procedure and its tested duration.
  No verified backup, no --swap.
- --link (-k): hard links, fast and space-efficient, but the new
  cluster shares files with the old: once the new cluster has run,
  the old cluster must never be started again. Rollback after first
  new-cluster start is restore-from-backup, same as --swap, with
  none of --swap's speed advantage on many-relation clusters.
  Prefer --clone or --swap; use --link only where neither applies
  and say why.
- --copy-file-range: kernel-optimized copy on Linux/FreeBSD; the
  old cluster stays intact. The safe fallback where reflinks are
  unavailable and disk space allows a second copy.
- --copy (default): plain copy, old cluster intact, slowest and
  most disk. Acceptable for small clusters; the default being safe
  is not a reason to skip the mode decision on large ones.

Filesystem awareness is part of the decision: confirm the actual
filesystem and mount options of both data directories (reflink
support can be disabled at mkfs or mount time on XFS), and confirm
old and new directories are on the same filesystem for --link,
--clone, and --swap. Discovering this during the window converts a
planned upgrade into an improvised one.

## 2. Pre-checks

- Run --check with the intended transfer flag, always. A bare
  --check validates a different upgrade than the one you will run:
  mode-specific filesystem and compatibility checks only fire when
  the flag is present.
- Use --jobs to parallelize checks and upgrade work across
  databases; size it to available CPU and I/O, not to core count
  alone, on storage that is also serving the backup verification.
- Verify the backup restores before the window for any mode that
  destroys rollback (--swap, --link after start). "Backup job
  succeeded" is not verification; a restored instance that starts
  and answers a query is.
- Freeze schema changes and long-running transactions ahead of the
  window; pg_upgrade refuses or waits on prepared transactions and
  logical replication slots need their own upgrade plan.

## 3. Statistics transfer (PostgreSQL 18)

- PostgreSQL 18 preserves standard optimizer statistics across the
  upgrade by default. This removes the classic post-upgrade
  cold-plan regression where the first hours run on empty statistics.
- --no-statistics opts out. Use it only with a stated reason (for
  example, statistics known to be corrupt or wildly stale) and a
  scheduled analyze before traffic returns; otherwise the opt-out
  reintroduces the regression it exists to prevent.
- Extended statistics (CREATE STATISTICS) are not transferred.
  After upgrade, populate only what is missing:
  vacuumdb --all --analyze-in-stages --missing-stats-only.
  --missing-stats-only is the point: a full analyze of everything
  burns the window re-deriving statistics that already transferred.
  --analyze-in-stages gives usable statistics early and refines
  them, instead of leaving the planner blind until a full pass ends.
- Compare a small set of known query plans before and after. A plan
  flip on a critical query is a finding to record even if the
  upgrade itself succeeded.

## 4. Artifacts, durability, and cleanup

- Working files, schema dumps, and logs land in
  <new_datadir>/pg_upgrade_output.d/<timestamp>/. Retain that
  directory until the upgrade is accepted and the rollback window
  has closed; it is the evidence trail if post-upgrade behaviour
  is questioned. Deleting it during cleanup in the same window is
  forbidden.
- --no-sync (-N) skips fsync waits. Testing only. A production
  upgrade that skips sync has traded crash safety for minutes.
- Old-cluster disposition is a separate, later decision: keep it
  (where the mode allows) until acceptance, then remove it under
  the normal data-retention process, not as part of the upgrade
  script. For --swap and --link, record that the old cluster is
  already unusable so nobody plans a rollback onto it.

## 5. Acceptance checklist

- [ ] Mode chosen, reason recorded, filesystem support confirmed.
- [ ] --check run with the intended mode flag, output retained.
- [ ] Backup verified by restore (mandatory for --swap/--link).
- [ ] Statistics: transferred by default, or --no-statistics reason
      recorded; missing-stats vacuumdb run for extended statistics.
- [ ] Critical query plans compared pre/post.
- [ ] pg_upgrade_output.d retained; old-cluster state recorded.

Author: Felix lane BZ, 2026-12-24. Refs #27198, #21513, #18437,
#20785.
