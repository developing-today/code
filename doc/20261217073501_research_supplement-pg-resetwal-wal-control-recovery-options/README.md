# Research Supplement: PostgreSQL `pg_resetwal` WAL and `pg_control` Recovery

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b288` / `code-producer-seat` / Track H (`H379`-`H381`)
- **Primary Source**: [Documentation: pg_resetwal - PostgreSQL](https://www.postgresql.org/docs/current/app-pgresetwal.html)

## 1. Purpose, Safety Guardrails, and Mandatory Post-Reset Procedure

`pg_resetwal` clears the write-ahead log (WAL) and optionally resets control metadata in `pg_control` when WAL or `pg_control` corruption prevents PostgreSQL from starting. It is strictly a **last-resort** salvage utility:

- **No `PGDATA` env fallback**: For safety, the cluster data directory MUST be passed explicitly via `-D datadir` / `--pgdata=datadir`; `pg_resetwal` ignores `PGDATA`.
- **Single-version, offline execution**: Works only with servers of the same major version, requires read/write access as the server install user, and refuses to run if a server lock file exists in `datadir` (operators must verify no server process is alive before removing a stale crash lock file).
- **Mandatory post-reset workflow**: After starting a cluster recovered via `pg_resetwal`, do **not** run data-modifying operations before dumping the database (`pg_dump` / `pg_dumpall`), as modifications can worsen latent corruption. Re-initialize a clean cluster and reload from the dump.

## 2. Diagnostic, Force, and Manual Counter-Override Options

1. **`-n` / `--dry-run`**: Prints values reconstructed from `pg_control` alongside the values that would be written, then exits without modifying files. Always run `-n` before `-f`.
2. **`-f` / `--force`**: Required when the server did not shut down cleanly or when `pg_resetwal` cannot determine valid `pg_control` state.
3. **Manual Counter Derivation (when `pg_control` is unreadable; accepts `0x` hex)**:
   - **`-u xid` / `--oldest-transaction-id=xid`**: Smallest hexadecimal filename in `pg_xact` multiplied by `1048576` (`0x100000`) -- e.g., `0007` -> `-u 0x700000`.
   - **`-x xid` / `--next-transaction-id=xid`**: Largest hexadecimal filename in `pg_xact`, plus one, multiplied by `0x100000` -- e.g., `0011` -> `-x 0x1200000`.
   - **Multixact member offset**: Largest hexadecimal filename in `pg_multixact/members`, plus one, multiplied by `52352` (`0xCC80`).
4. **Structural Cluster Parameters**:
   - **`--wal-segsize`**: Sets WAL segment size in megabytes (power of 2 between `1` and `1024`), allowing in-place segment-size adjustment on a cleanly stopped cluster without re-running `initdb`.
   - **`--char-signedness=signed|unsigned`**: Sets default `char` signedness (for clusters upgraded via `pg_upgrade` from versions prior to PostgreSQL 18, match the prior platform's default `char` signedness).

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the PostgreSQL documentation URL resolves and matches the `pg_resetwal` flags and hex multipliers cited above.

## Follow-up

- [RUNBOOK.md](RUNBOOK.md) — dry-run and dump/reload runbook (#27185).
