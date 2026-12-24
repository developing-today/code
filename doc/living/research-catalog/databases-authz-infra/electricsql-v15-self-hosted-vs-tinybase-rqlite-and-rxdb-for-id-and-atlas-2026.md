# ElectricSQL `v1.5` Self-Hosted vs. TinyBase, `rqlite` & RxDB for `id` & `atlas`

- **Slug**: `electricsql-v15-vs-tinybase-rqlite-rxdb-starter`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b049` (`research-library-lane4-b049-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [ElectricSQL (`v1.0`–`v1.5+`, 2025–Dec 2026) Deep Dive](./electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md)
  - [rqlite (`v9`–`v10.10.2`, 2025–2026) Deep Dive](./rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md)

## Sync Architecture Comparison

| Engine                 | Read Sync                     | Offline Write Sync                  | Backend Requirement                    | Best Fit in Our Stack                     |
| :--------------------- | :---------------------------- | :---------------------------------- | :------------------------------------- | :---------------------------------------- |
| **ElectricSQL `1.5+`** | CDN-cacheable HTTP Shape logs | App-implemented                     | PostgreSQL + Elixir sync daemon        | Read-heavy Postgres-backed dashboards     |
| **RxDB**               | Pull/push HTTP replication    | Built-in client DB + conflict hooks | Any backend (bring your own endpoints) | Browser/JS NoSQL local-first apps         |
| **rqlite `v10.10`**    | Server-side Raft SQLite + CDC | Not a browser sync engine           | Self-contained Go binary               | `fleet` / homelab HA control-plane tables |
