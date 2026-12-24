# PostgreSQL `pg_combinebackup`: Reconstructing Synthetic Full Backups from Incremental Backup Chains

- **Track / Cells**: Track H (`H352`-`H354`)
- **Batch**: `21513-b267`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

Introduced in **PostgreSQL 17** alongside `pg_basebackup --incremental=<old_manifest_file>`, **`pg_combinebackup`** is a client-side utility that reconstructs a standalone **synthetic full backup** from an initial full base backup and one or more subsequent incremental backups.

Because an incremental backup stores only blocks modified since its predecessor (tracked via WAL summarization on the server), PostgreSQL cannot start recovery directly from an incremental backup directory. Operators must first run `pg_combinebackup` to synthesize a complete data directory, after which standard WAL replay brings the cluster to a consistent point-in-time state.

## Chain Chaining and Output Semantics

- **Ordered Inputs**: `pg_combinebackup` accepts the base backup followed by each dependent incremental backup in chronological order and writes the reconstructed cluster to the required `-o` / `--output=outputdir` directory.
- **Composable Synthetic Full Backups**: Because the output is a complete synthetic full backup complete with its own `backup_manifest`, that synthetic output can itself serve as the starting full backup for future `pg_combinebackup` invocations, allowing operators to collapse and retire older backup chains.
- **Tablespace Relocation**: `-T olddir=newdir` (`--tablespace-mapping`) relocates tablespace directories during reconstruction.

## Copy Modes and Filesystem Optimization

`pg_combinebackup` offers four file-materialization strategies to balance I/O speed, disk footprint, and safety:

1. **`--copy` (Default)**: Performs standard block-by-block file copies into the output directory.
2. **`--clone`**: Uses filesystem reflink/CoW cloning to share unmodified extents instantaneously. Supported on Linux (kernel 4.5+) with Btrfs or reflink-enabled XFS, and on macOS with APFS; errors if unsupported by the target filesystem.
3. **`--copy-file-range`**: Uses the `copy_file_range` system call (Linux and FreeBSD) for kernel-accelerated copies or extent sharing depending on filesystem capabilities.
4. **`-k` / `--link`**: Creates hard links instead of copying unchanged files when inputs and output reside on the same filesystem. (If a backup manifest lacks a checksum of the requested algorithm, files are still read block-by-block to compute manifest checksums.)

## Manifests, Durability, and Operational Caveats

- **Backup Manifest Generation**: By default, `pg_combinebackup` writes a fresh `backup_manifest` (verifiable with `pg_verifybackup`) using `CRC32C` checksums (configurable via `--manifest-checksums` to `NONE`, `CRC32C`, `SHA224`, `SHA256`, `SHA384`, or `SHA512`, or disabled via `--no-manifest`).
- **Durability Controls**: By default, `pg_combinebackup` recursively `fsync`s all output files (`--sync-method=fsync`; `syncfs` is also available). `-N` / `--no-sync` skips durability flushing and should be restricted to non-production testing.
- **Dry-Run Diagnostics**: `-n` / `--dry-run` combined with `-d` / `--debug` validates the backup chain and reports planned reconstruction work without creating output files.
- **Data Checksum State Changes**: If a cluster's page checksum state was toggled via `pg_checksums` mid-chain, take a fresh full backup rather than continuing incremental chains; otherwise, checksums must be disabled and optionally re-enabled on the reconstructed directory to avoid mismatch errors.

## Primary Sources

- [PostgreSQL Documentation: pg_combinebackup](https://www.postgresql.org/docs/current/app-pgcombinebackup.html)
- [PostgreSQL Documentation: pg_basebackup](https://www.postgresql.org/docs/current/app-pgbasebackup.html)
- [PostgreSQL 17 Release Notes](https://www.postgresql.org/docs/17/release-17.html)
