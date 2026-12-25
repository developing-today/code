# Research Supplement: PostgreSQL `pg_upgrade` Transfer Modes and Statistics Preservation

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b290` / `code-producer-seat` / Track H (`H382`-`H384`)
- **Primary Source**: [Documentation: pg_upgrade - PostgreSQL](https://www.postgresql.org/docs/current/pgupgrade.html)

## 1. File Transfer Modes and Trade-Offs

`pg_upgrade` upgrades PostgreSQL data directories across major versions without a full logical dump/reload, offering five file-transfer modes:

1. **`--copy`** (default): Copies relation files to the new cluster; leaves the old cluster intact but requires extra disk space and copy I/O time.
2. **`--link` (`-k`)**: Creates hard links instead of copying; fast and space-efficient, but modifying the new cluster mutates shared files so the old cluster cannot be started safely once the new cluster runs.
3. **`--clone`**: Uses filesystem reflinks (copy-on-write cloning) on supported OS/filesystems -- Linux kernel 4.5+ with Btrfs or reflink-enabled XFS, and macOS APFS -- delivering near-instantaneous transfer while leaving the old cluster untouched (errors if unsupported).
4. **`--copy-file-range`**: Uses the `copy_file_range` syscall on Linux and FreeBSD for kernel-optimized copies (or block-sharing where supported by the filesystem).
5. **`--swap`** (PostgreSQL 18+, upgrading from PostgreSQL 10+): Moves data directories from the old cluster into the new cluster and swaps in newly generated system catalog files. Outperforms `--link`, `--clone`, `--copy`, and `--copy-file-range` on clusters with many relations, at the cost of rendering the old cluster unusable afterward (requiring a prior backup for rollback).

## 2. Pre-Checks, Parallelism, Statistics, and Artifacts

- **Mode-Aware `--check`**: Always pass the intended transfer flag (`--link`, `--clone`, `--copy-file-range`, or `--swap`) alongside `--check` so filesystem and compatibility checks validate the real upgrade path.
- **Parallel Execution (`--jobs`)**: Parallelizes both cluster upgrade operations and (in PostgreSQL 18+) pre-upgrade checks across multiple databases.
- **Optimizer Statistics Preservation**: PostgreSQL 18+ preserves standard optimizer statistics across major upgrades by default (opt out with `--no-statistics`), avoiding cold-plan regressions immediately after cutover. Extended statistics (`CREATE STATISTICS`) are not transferred; run `vacuumdb --all --analyze-in-stages --missing-stats-only` post-upgrade to populate only missing stats.
- **Durability and Logs**: `--no-sync` (`-N`) skips fsync waits (useful for testing only, unsafe in production). Working files and schema dumps are written under `<new_datadir>/pg_upgrade_output.d/<%Y%m%dT%H%M%S>`.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the PostgreSQL `pg_upgrade` documentation URL resolves and matches the modes and options above.
