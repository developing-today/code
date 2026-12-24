# Starter Draft: Syncthing `v2` (3-Connection BEP + SQLite) vs. `iroh-blobs` for `Fleet` & Homelab Sync

- **Slug**: `syncthing-v2-3-conn-bep-vs-iroh-blobs-for-fleet-and-homelab-sync-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`syncthing-v2-2025-2026-sqlite-backend-3-connection-bep-and-rolling-hash-removal-2026.md`](./syncthing-v2-2025-2026-sqlite-backend-3-connection-bep-and-rolling-hash-removal-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Evaluate Syncthing `v2.0+` (SQLite index, 1-metadata + 2-data connection split, delete-wins conflicts) against `iroh-blobs` for mutable workstation/homelab directory sync, and extract the dedicated metadata-vs-data connection split for `id`'s sync transport.

## Open Questions for `r2` Promotion

1. How much does Syncthing `v2`'s 3-connection default reduce index-sync tail latency during saturated bulk transfers?
2. Should our NixOS homelab config pin `--db-delete-retention-interval=0` to prevent cold-backup resurrection after 6 months?
3. Where is the clean boundary between Syncthing (mutable user folders) and `iroh-blobs` (immutable content-addressed `id`/`Launchpad` artifacts)?
