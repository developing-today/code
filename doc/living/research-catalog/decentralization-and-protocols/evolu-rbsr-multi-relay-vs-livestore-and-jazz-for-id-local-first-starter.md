# Starter Draft: Evolu (RBSR + Multi-Relay Symmetric E2EE SQLite) vs. LiveStore & Jazz for `id`

- **Slug**: `evolu-rbsr-multi-relay-vs-livestore-and-jazz-for-id-local-first-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md`](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md), [`negentropy-rbsr-set-reconciliation-nip77-rust-2026.md`](./negentropy-rbsr-set-reconciliation-nip77-rust-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Compare Evolu's MIT-licensed RBSR + multi-relay 256-bit symmetric E2EE SQLite architecture against LiveStore (dual-SQLite, `0.4.0+` license shift) and Jazz (CoValues E2EE groups) to inform `id`'s local-first sync and Cloudflare relay design.

## Open Questions for `r2` Promotion

1. How does Evolu's RBSR wire format compare in bandwidth and RTTs to Negentropy 1D RBSR over `(updated_at, blake3_id)`?
2. What is the storage growth rate of Evolu's full-history SQLite tables over 100K+ edits, and how should `id` handle compaction/pruning?
3. Can `id` combine Evolu's symmetric per-owner E2EE with MLS/Keyhive for shared multi-user spaces?
