# Starter: Rocicorp Zero `v1.0` Self-Hosted `zero-cache` and Server-Authoritative Mutators (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 051)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [Rocicorp Zero `v1.0` Deep Dive](./rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md)

## Adoption Checklist

1. **Verify Postgres 15+ constraints first**: Enable logical replication, ensure `zero-cache`'s Replication Manager has a direct Postgres connection (no PgBouncer), and confirm your synced tables do not rely on Postgres views, array columns, or JSON-path filtering.
2. **Split `zero-cache` roles in production**: Deploy a single private **Replication Manager** and horizontally scaled public **View Syncers** via Apache 2.0 Docker images.
3. **Write dual-execution mutators**: Implement domain validation and conflict resolution in TypeScript mutators that run optimistically on the client and authoritatively against Postgres on the server.
4. **Compare offline requirements**: If you need deep multi-day offline mobile SQLite or non-TS SDKs, evaluate [PowerSync](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md) instead.
