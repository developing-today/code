# Research Supplement: PostgreSQL `pg_archivecleanup` WAL Archive Maintenance

- **Batch**: `21513-b281` (`Track H`, cells `H370`-`H372`)
- **Primary Source**: PostgreSQL Documentation -- `pg_archivecleanup` (`https://www.postgresql.org/docs/current/pgarchivecleanup.html`)
- **Scope**: Additive, docs-only PostgreSQL operations reference covering `pg_archivecleanup` invocation modes, `archive_cleanup_command` (`%r`) integration, compressed WAL extension stripping, backup-history cleanup, and dry-run verification.

## 1. Synopsis and Operating Modes

`pg_archivecleanup` removes WAL files older than a specified cutoff file (`oldestkeptwalfile`) from a writable WAL archive directory (`archivelocation`):

```text
pg_archivecleanup [ option ... ] archivelocation oldestkeptwalfile
```

It supports two operating modes:

- **Standby `archive_cleanup_command` integration** (PostgreSQL 9.0+): Invoked automatically at each standby restartpoint with `%r` expanding to the last WAL segment required for recovery, e.g. `archive_cleanup_command = 'pg_archivecleanup -d /mnt/standby/archive "%r" 2>>cleanup.log'`.
- **Standalone maintenance utility** (PostgreSQL 8.0+): Invoked manually or from backup-pruning scripts using a base-backup `.backup` filename or explicit WAL segment name as the retention floor.

## 2. Command-Line Flags and Diagnostic Environment

| Flag        | Long Form                | Behavior                                                                                                                        |
| :---------- | :----------------------- | :------------------------------------------------------------------------------------------------------------------------------ |
| `-b`        | `--clean-backup-history` | Also deletes `.backup` history files older than `oldestkeptwalfile`.                                                            |
| `-d`        | `--debug`                | Emits detailed diagnostic logs to `stderr`.                                                                                     |
| `-n`        | `--dry-run`              | Prints filenames that would be deleted to `stdout` without removing them.                                                       |
| `-x ext`    | `--strip-extension=ext`  | Strips a compression suffix (e.g., `-x .gz`) from archive filenames before evaluating whether they precede `oldestkeptwalfile`. |
| `-V` / `-?` | `--version` / `--help`   | Prints version or CLI usage information and exits.                                                                              |

Diagnostic colorization obeys `PG_COLOR` (`always`, `auto`, or `never`).

## 3. Operational Guardrails

- **Filesystem permissions**: `archivelocation` must be readable and writable by the server-owning OS user.
- **Compressed archive mismatch risk**: Omitting `-x` / `--strip-extension` when `archive_command` appends `.gz`, `.zst`, or `.lz4` causes `pg_archivecleanup` to skip compressed WAL segments silently, allowing the archive volume to fill up.
- **Shared archive caution**: Using `archive_cleanup_command` on a single standby against an archive shared by multiple standbys or a PITR base-backup retention window can delete WAL segments still required by slower replicas or point-in-time recovery.

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It summarizes upstream PostgreSQL `pg_archivecleanup` behavior for database operations reference without modifying repository code or claiming compiled verification.

| Flag        | Long Form                | Behavior                                                                                                                        |
| :---------- | :----------------------- | :------------------------------------------------------------------------------------------------------------------------------ |
| `-b`        | `--clean-backup-history` | Also deletes `.backup` history files older than `oldestkeptwalfile`.                                                            |
| `-d`        | `--debug`                | Emits detailed diagnostic logs to `stderr`.                                                                                     |
| `-n`        | `--dry-run`              | Prints filenames that would be deleted to `stdout` without removing them.                                                       |
| `-x ext`    | `--strip-extension=ext`  | Strips a compression suffix (e.g., `-x .gz`) from archive filenames before evaluating whether they precede `oldestkeptwalfile`. |
| `-V` / `-?` | `--version` / `--help`   | Prints version or CLI usage information and exits.                                                                              |
