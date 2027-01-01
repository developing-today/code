# CockroachDB `v26.3.8` (Dec 2026): Constraint/LDR/DLQ Privilege Escalation Fixes, `addgeometrycolumn` SQLi, and Security Observability

- **Series:** `research-library-lane4-b238-v1` (Lane 4 — Databases, AuthZ & Infra)
- **Tracking:** `Refs #20785`
- **Date:** 2027-01-01
- **Scope:** CockroachDB `v26.3.8` (released 2026-12-16; prior patch `v26.3.7` on 2026-12-03), `v26.1` EOL status (2026-08-02), privilege-escalation hardening in constraint validation and Logical Data Replication (LDR), and relevance to `fleet` and `super`.

## Executive Summary

On December 16, 2026, Cockroach Labs released **`CockroachDB v26.3.8`** ([release notes](https://docs.cockroachlabs.com/docs/releases/v26.3), [downloads archive](https://docs.cockroachlabs.com/docs/releases/downloads-archive)), closing multiple **SQL-to-admin privilege-escalation paths** involving `crdb_internal.execute_internally`, a **SQL injection** vulnerability in `addgeometrycolumn`, and a **TLS FIPS curve interoperability** restriction. Meanwhile, **`CockroachDB v26.1`** reached end of support on **August 2, 2026** ([`v26.1` docs](https://docs.cockroachlabs.com/docs/releases/v26.1)).

The unifying root cause across the `v26.3.8` privilege-escalation fixes is **internal node-level execution authority leaking into user-supplied SQL expressions** (UDFs inside `CHECK` constraints, foreign keys, RLS policies, virtual computed columns, LDR stream functions, triggers, and pre-created DLQ tables).

## Security Fixes & Hardening in `v26.3.8`

| Area | Vulnerability / Change | Remediation in `v26.3.8` |
| --- | --- | --- |
| Constraint & schema-changer validation | Users with `CREATE TABLE` and `CREATE FUNCTION` could escalate to admin by attaching a `CHECK` constraint, FK, RLS `USING` clause, or virtual computed column calling a UDF that invoked `crdb_internal.execute_internally`; validation ran under internal node-level privileges inherited via `SECURITY INVOKER`. | Constraint, `NOT NULL`, FK, and enum-value-removal validation now execute under the **schema-change issuer's privileges** instead of internal node-level privileges. |
| Logical Data Replication (LDR) writer | Writer-side internal-executor sessions ran with internal node-level privileges, letting any user with `REPLICATIONDEST` escalate to admin via `CREATE LOGICAL REPLICATION STREAM ... WITH FUNCTION`, `CHECK`, computed columns, RLS expressions, or triggers calling `crdb_internal.execute_internally`. | LDR writer sessions now run with the **stream creator's privileges** scoped to destination tables; destination RLS policies are bypassed for the writer so replicated rows apply instead of being rejected. |
| LDR dead-letter queue (DLQ) | An attacker with `CREATE` on the destination database could pre-create the predictably named DLQ table with extra columns, `CHECK` constraints, or triggers evaluated under the LDR job owner's identity. | The DLQ writer now **refuses to use a DLQ table** not owned by the node user or not created by the LDR job. |
| Spatial built-in (`addgeometrycolumn`) | `column_name` and `shape` arguments were passed unescaped into an internal SQL statement (SQL injection). | Escaping / query construction fixed in `addgeometrycolumn`. |
| FIPS TLS curve selection | An overly restrictive TLS curve preference limited FIPS mode to `P-256`. | Removed restriction; CockroachDB now uses **Go's native FIPS curve selection** for broader client interoperability. |
| Zone config auditing | `ALTER ... CONFIGURE ZONE` auditing did not uniformly log non-admin users. | Zone configuration changes now emit a `zone_config_audit` event to the `SENSITIVE_ACCESS` audit channel for **all users**. |
| Auth policy metrics | Missing cluster-level metrics for password policy compliance. | Added `auth.min_password_length` and `auth.password_encryption.is_scram` (`1` for `SCRAM-SHA-256`, `0` for `crdb-bcrypt`). |
| Admin UI dependencies | Known frontend JS advisories. | Updated `lodash` (`4.18.1`), `immer` (`9.0.21`), `elliptic` (`6.6.1`), and `bn.js` (`4.12.3` / `5.2.3`). |

## Design Trade-Offs & Operational Implications

1. **Privilege scoping vs. LDR replication reliability:** Dropping LDR writer privileges from internal node-level down to the stream creator's privileges closes the escalation path, but required explicitly **bypassing destination RLS policies** for the writer so rows replicate cleanly rather than failing if the stream creator lacks row-level visibility.
2. **Defense-in-depth for predictable internal table names:** The DLQ pre-creation bug illustrates a broader multi-tenant SQL hazard—any background job that writes into a predictably named table in a user-writable database must assert table ownership and creation provenance before writing.
3. **Version lifecycle discipline:** Clusters still on `v26.1` have been out of support since `2026-08-02`; teams tracking the `v26.3.x` innovation branch should treat `v26.3.8` as the security floor (note: experimental downloads are excluded from support/SLA commitments).

## Concrete Relevance to `fleet` and `super`

1. **Audit multi-tenant SQL / UDF privileges.** If `fleet` or `super` ever grants non-admin tenants `CREATE TABLE` + `CREATE FUNCTION` or `REPLICATIONDEST` on CockroachDB `v26.3.x`, upgrade immediately to `>= v26.3.8`.
2. **Wire `auth.min_password_length` and `auth.password_encryption.is_scram` into monitoring.** Alert if any cluster falls back to `crdb-bcrypt` (`0`) or weakens minimum password length.
3. **Monitor `zone_config_audit` in `SENSITIVE_ACCESS` logs** to detect unintended data-locality or replication-zone drift across tenants.
4. **Apply the same DLQ ownership check pattern** to any custom outbox/DLQ automation running inside user-accessible Postgres or distributed-SQL databases.

## Related Research Notes

- [CockroachDB 25.2–25.4 LTS and 26.1: CSPANN vector index, Go 1.25, FIPS 140-3, and isolation fixes](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
- [CockroachDB 26.4: skip-level upgrades, custom RPC, and RLS SAN hardening](./cockroachdb-264-skip-level-upgrades-custom-rpc-and-rls-san-hardening-2026.md)
- [CockroachDB v26.4.3 (Dec 2026): Go 1.26.11, CVE-97054, key-size guardrails, and global table buffering](./cockroachdb-v2643-dec-2026-go-12611-cve-97054-key-size-guardrails-global-table-buffering-and-aegis-mcp-2026.md)
- [CockroachDB v26.2.15 LTS and v26.4 (Dec 2026): post-quantum X25519MLKEM768 and ECDSA P-384](./cockroachdb-v26215-lts-and-v264-dec-2026-post-quantum-x25519mlkem768-pqc-only-ecdsa-p384-aes256-jwk-fix-viewactivityredacted-and-arm64-minlz-hardening-for-fleet-and-super-2026.md)
- [GCP AlloyDB for PostgreSQL and AlloyDB Express (2025–2026): PG19 preview, z4d ScaNN, and Omni operator](./gcp-alloydb-for-postgresql-and-alloydb-express-2025-2026-pg19-preview-z4d-scann-memory-estimator-omni-operator-190-and-vs-cloud-sql-and-cloudnativepg-for-fleet-and-launchpad-2026.md)

## Follow-Up Queue (Lane 4)

- **AlloyDB for PostgreSQL Dec 2026 updates** ([release notes](https://docs.cloud.google.com/alloydb/docs/release-notes)): **Parameterized Secure Views GA** (2026-12-01, [summary](https://dritestudio.co.th/en/article/alloydb-parameterized-secure-views-ga-2026)) for database-level per-tenant access control, **PostgreSQL 19 Preview** (2026-12-16), and **Optimized AI functions GA** (2026-12-22, online blocking training default `60s` timeout via `google_ml_integration.proxy_models_training_wait_timeout` and `auto`/`random`/`stratified`/`uncertainty` sampling strategies).
