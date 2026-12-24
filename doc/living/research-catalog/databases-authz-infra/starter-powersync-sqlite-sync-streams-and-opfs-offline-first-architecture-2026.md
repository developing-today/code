# Starter: PowerSync SQLite Sync Streams and OPFS Offline-First Architecture (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 051)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [PowerSync (`2025`–`2026`) Deep Dive](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)

## Adoption Checklist

1. **Choose Pre-Synced Buckets vs. Sync Streams**: Use upfront Sync Rules buckets for guaranteed offline-first mobile data, and **Sync Streams** for contextual just-in-time web route data with TTL/LRU cache eviction.
2. **Enable OPFS & Rust Sync Client**: On Web, configure the OPFS VFS for fast SQLite persistence; across mobile/desktop SDKs, standardize on the unified Rust-based sync client (and enable `SQLite3MultipleCiphers` for sensitive local data).
3. **Enforce AuthZ at both boundaries**: Scope reads strictly inside server-side Sync Rules / Sync Streams, and validate every client mutation in your backend write-back API.
