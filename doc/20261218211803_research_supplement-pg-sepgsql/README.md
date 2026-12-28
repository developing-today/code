# Research Supplement: PostgreSQL -- `sepgsql` (SELinux MAC Module)

- **Batch**: `21513-b364` (`code-producer-seat`)
- **Track / Cells**: Track H (`H481`-`H483`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _F.42. `sepgsql` -- SELinux-, label-based mandatory access control (MAC) security module_ -- https://www.postgresql.org/docs/current/sepgsql.html

## 1. User-Space Object Manager Architecture and Installation Constraints (H481)

`sepgsql` integrates PostgreSQL with Linux SELinux as a **user-space object manager**, adding a centralized label-based Mandatory Access Control (MAC) layer on top of PostgreSQL's built-in discretionary access control (DAC):

- **Platform & Build Requirements**: Linux 2.6.28+ with SELinux enabled and `libselinux` (`--with-selinux` for autoconf or `-Dselinux=enabled` for meson); unavailable on non-Linux platforms.
- **Strict Preload Requirement**: Must be loaded via `shared_preload_libraries` in `postgresql.conf` (loading via `LOAD` or `local_preload_libraries` will not function correctly). After loading, `sepgsql.sql` must be executed in each database to install label-management functions and initialize security labels (`SECURITY LABEL` DDL).
- **Superuser Catalog Restriction**: Unlike standard PostgreSQL DAC, `sepgsql` prohibits even database superusers from modifying system catalogs via DML commands or directly referencing/modifying TOAST tables.

## 2. GUC Parameters, Session Domain Transitions, and Label Functions (H482)

- **GUC Parameters**:
  - `sepgsql.permissive` (boolean, default `off`, `PGC_POSTMASTER` -- `postgresql.conf` or server CLI only): Runs `sepgsql` in permissive mode for testing even when host SELinux is enforcing.
  - `sepgsql.debug_audit` (boolean, default `off`): Forces printing of audit messages regardless of system policy `dontaudit` settings.
- **SQL Functions**:
  - `sepgsql_getcon() -> text`: Returns the current client session's SELinux security context (domain).
  - `sepgsql_setcon(text) -> boolean`: Switches the current session's client domain to a new domain if permitted by the active SELinux policy (used by trusted procedures to transition effective labels safely).
  - `sepgsql_restorecon(text) -> boolean`: Initializes/restores security labels for all objects in the current database using the system default specfile (when `NULL`) or a named specfile.

## 3. Spec-Gen Invariants and Test Targets (H483)

- **SELinux MAC Policy & Enforcement Test Targets**:
  1. Verify `sepgsql` refuses to activate or warns/fails when omitted from `shared_preload_libraries`.
  2. Verify `sepgsql.permissive` cannot be altered at runtime via `SET` or `ALTER SYSTEM` reload (requires server restart).
  3. Verify direct DML against `pg_catalog` tables and direct access to TOAST tables are denied even for a PostgreSQL superuser when `sepgsql` is enforcing.
  4. Verify `sepgsql_setcon(...)` succeeds only for policy-permitted domain transitions and fails cleanly without altering `sepgsql_getcon()` when denied by SELinux policy.
- **Primary Source**: PostgreSQL Documentation, _F.42. `sepgsql` -- SELinux-, label-based mandatory access control (MAC) security module_ -- https://www.postgresql.org/docs/current/sepgsql.html
