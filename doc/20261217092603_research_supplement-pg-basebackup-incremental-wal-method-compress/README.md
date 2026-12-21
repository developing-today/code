# PostgreSQL `pg_basebackup`: Incremental Backups, WAL Methods, Compression, and Standby Constraints

- **Batch**: `21513-b292` (`Track H`, cells `H385`-`H387`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**:
  - https://www.postgresql.org/docs/current/app-pgbasebackup.html (PostgreSQL Documentation -- `pg_basebackup`)

## 1. Core Modes, Checkpoints, and Durability

`pg_basebackup` creates a consistent physical base backup of a running PostgreSQL cluster over the streaming replication protocol without blocking concurrent read/write clients:

- **Output Formats (`-F` / `--format`)**: `plain` (`-Fp`) writes files directly to an empty target directory (syncing data, WAL, and tablespace filesystems unless `-N`/`--no-sync` is passed for non-production testing); `tar` (`-Ft`) emits one tar archive per tablespace (and accepts `-D -` to stream to `stdout`).
- **Checkpoint Control (`-c` / `--checkpoint`)**: `spread` (default) paces checkpoint I/O across `checkpoint_completion_target` to protect foreground latency; `fast` triggers an immediate checkpoint to start streaming sooner at the cost of a brief I/O spike.
- **Recovery Configuration (`-R` / `--write-recovery-conf`)**: Writes `standby.signal` and appends primary connection settings into `postgresql.auto.conf` for rapid standby provisioning.
- **Error Cleanup (`-n` / `--no-clean`)**: By default, `pg_basebackup` removes newly created target/WAL directories on failure; `-n` preserves partial output for post-mortem diagnosis.

## 2. Incremental Backups (`-i` / `--incremental`)

PostgreSQL supports native block-level incremental base backups via `-i old_manifest_file` / `--incremental=old_manifest_file`:

- The client uploads the `backup_manifest` from a prior full or incremental backup to the server, which relies on WAL summarization to transmit only changed blocks and metadata.
- **Mandatory Reconstruction**: An incremental backup directory **cannot** be booted directly as a PostgreSQL data directory; operators must first merge the full base backup and its dependent incremental chain using `pg_combinebackup` before recovery.

## 3. Client-Side vs. Server-Side Compression (`-Z` / `--compress`)

Modern `pg_basebackup` supports flexible compression syntax:

```text
--compress=[{client|server}-]method[:detail]
```

- **Placement**: `client-` (default, except when `--target` directs output elsewhere) offloads CPU to the backup host; `server-` compresses before network transmission, reducing wire bandwidth at the expense of database server CPU.
- **Detail Specifiers**: `detail` can be an integer compression level (e.g., `--compress=gzip:9`) or a comma-separated list of `keyword=value` options supporting `level`, `long`, and `workers` (for parallel compression where supported by the chosen method). Note that tar compression appends method suffixes (such as `.gz`) automatically.

## 4. Taking Base Backups from a Standby

Taking `pg_basebackup` from a physical standby offloads I/O from the primary, subject to four key documented constraints:

1. **Primary `full_page_writes`**: `full_page_writes` MUST be enabled on the primary so all WAL required for the backup contains full-page images.
2. **No Backup History File**: The backup history file is not written into the backed-up cluster.
3. **No Forced WAL Switch with `-X none`**: A standby cannot force a WAL segment switch at backup completion; on low-write primaries with `-X none`, `pg_basebackup` may wait until the last required WAL segment rotates unless an operator runs `pg_switch_wal()` on the primary.
4. **Promotion Aborts Backup**: If the standby is promoted to primary while a backup is in flight, `pg_basebackup` fails.
