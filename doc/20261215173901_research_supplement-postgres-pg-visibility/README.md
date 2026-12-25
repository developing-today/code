# PostgreSQL `contrib/pg_visibility`: Visibility Map Inspection and Corruption Checks

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b216` / Track H (`H283`-`H285`)
- **Primary Reference**: PostgreSQL Documentation, _Appendix F.38: `pg_visibility` -- visibility map information and utilities_ (`https://www.postgresql.org/docs/current/pgvisibility.html`).

## 1. Purpose and Cost Model

The `pg_visibility` extension inspects a table's **visibility map (VM)** and compares VM bits (`all_visible`, `all_frozen`) against page-level `PD_ALL_VISIBLE` header bits and actual heap tuples, enabling administrators to audit index-only scan eligibility and detect visibility map corruption.

- **Cost Distinction**: Functions that read only the visibility map (such as `pg_visibility_map`) are lightweight because the VM is compact. Functions that inspect `PD_ALL_VISIBLE` or scan relation data blocks (`pg_check_frozen`, `pg_check_visible`) must read the table's data pages and are substantially more expensive on large relations.

## 2. Core Inspection, Integrity, and Recovery Functions

1. **`pg_visibility_map(relation regclass, blkno bigint, all_visible OUT boolean, all_frozen OUT boolean) RETURNS record`**: Returns the `all_visible` and `all_frozen` bits recorded in the VM for a specific block.
2. **`pg_check_frozen(relation regclass, t_ctid OUT tid) RETURNS setof tid`**: Scans pages marked `all_frozen` in the VM and returns TIDs of any non-frozen tuples found there. A non-empty result indicates **visibility map corruption**.
3. **`pg_check_visible(relation regclass, t_ctid OUT tid) RETURNS setof tid`**: Scans pages marked `all_visible` in the VM and returns TIDs of any tuples not visible to all transactions. A non-empty result likewise indicates **visibility map corruption**.
4. **`pg_truncate_visibility_map(relation regclass) RETURNS void`**: Truncates a table's VM to force it to be rebuilt by a subsequent `VACUUM` (until rebuilt, queries treat the VM as all zeroes, disabling VM-based index-only scan skips safely).

## 3. Privilege Boundaries

- By default, read/check functions in `pg_visibility` are executable only by **superusers** and members of the **`pg_stat_scan_tables`** predefined role.
- **`pg_truncate_visibility_map(regclass)`** is restricted strictly to **superusers**.

## 4. Spec-Gen and Verification Implications

- Database integrity verification runbooks should pair `pg_check_visible` and `pg_check_frozen` with expected empty-set assertions, enforce `pg_stat_scan_tables` least-privilege grants for read-only audits, and gate `pg_truncate_visibility_map` behind superuser recovery procedures followed by `VACUUM`.
- **Primary Reference**: PostgreSQL Documentation, *Appendix F.38: `pg_visibility` -- visibility map information and utilities* (`https://www.postgresql.org/docs/current/pgvisibility.html`).
