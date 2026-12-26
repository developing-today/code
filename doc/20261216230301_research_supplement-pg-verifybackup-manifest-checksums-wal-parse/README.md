# PostgreSQL `pg_verifybackup`: `backup_manifest` Checksums, Tar/Plain Formats, and WAL Verification

- **Track / Matrix Cells**: Track H (`H358`-`H360`)
- **Batch**: `21513-b272` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [PostgreSQL Documentation -- pg_verifybackup](https://www.postgresql.org/docs/current/app-pgverifybackup.html)

## 1. Verification Scope and Built-In Exceptions

`pg_verifybackup` validates the structural and cryptographic integrity of a PostgreSQL base backup against its `backup_manifest` file, detecting missing files, extra unexpected files, file size mismatches, checksum mismatches, and unreadable WAL segments required for recovery.

By default, `pg_verifybackup` intentionally ignores the presence, absence, or modification of `postgresql.auto.conf`, `standby.signal`, and `recovery.signal`, since backup workflows routinely create or edit those files during or after backup capture.

## 2. Format Support and Key CLI Options

| Option                             | Effect                                                                                                              |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `-F p` / `--format=plain`          | Verifies a plain directory layout matching the source cluster's data directory and tablespaces.                     |
| `-F t` / `--format=tar`            | Verifies tar-format backups (`base.tar`, `pg_wal.tar`, and `<oid>.tar` tablespaces, including compressed variants). |
| `-i path` / `--ignore=path`        | Repeatable relative path (file or subtree) excluded from extra/missing, size, and checksum checks.                  |
| `-m path` / `--manifest-path=path` | Reads `backup_manifest` from an alternate path outside the backup root.                                             |
| `-w path` / `--wal-path=path`      | Parses WAL files from an external directory or tar archive instead of `pg_wal`.                                     |
| `-s` / `--skip-checksums`          | Checks file presence and byte sizes only, skipping full-file checksum reads for faster triage.                      |
| `-n` / `--no-parse-wal`            | Skips WAL parsing via `pg_waldump`.                                                                                 |
| `-e` / `--exit-on-error`           | Stops immediately on the first detected error instead of reporting all errors.                                      |

## 3. Version Coupling and Restore-Drill Boundary

- **WAL Verification Version Match**: Data-file manifest checks work across server versions that emit `backup_manifest`, but WAL verification invokes `pg_waldump` and requires the major version of `pg_verifybackup` matching the cluster that generated the backup.
- **Not a Substitute for Test Restores**: `pg_verifybackup` proves archive completeness and manifest integrity, but does not execute crash recovery or query validation; production backup drills should pair `pg_verifybackup` with periodic isolated cluster startup tests.
  | Option | Effect |
  |---|---|
  | `-F p` / `--format=plain` | Verifies a plain directory layout matching the source cluster's data directory and tablespaces. |
  | `-F t` / `--format=tar` | Verifies tar-format backups (`base.tar`, `pg_wal.tar`, and `<oid>.tar` tablespaces, including compressed variants). |
  | `-i path` / `--ignore=path` | Repeatable relative path (file or subtree) excluded from extra/missing, size, and checksum checks. |
  | `-m path` / `--manifest-path=path` | Reads `backup_manifest` from an alternate path outside the backup root. |
  | `-w path` / `--wal-path=path` | Parses WAL files from an external directory or tar archive instead of `pg_wal`. |
  | `-s` / `--skip-checksums` | Checks file presence and byte sizes only, skipping full-file checksum reads for faster triage. |
  | `-n` / `--no-parse-wal` | Skips WAL parsing via `pg_waldump`. |
  | `-e` / `--exit-on-error` | Stops immediately on the first detected error instead of reporting all errors. |
