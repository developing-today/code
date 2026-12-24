# Radicle 1.10 COBs & Seed Nodes vs Drive Patch-Series for `developing-today/code` (Starter Draft)

- **Slug**: `radicle-110-cobs-and-seed-nodes-vs-drive-patch-series-for-code-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter draft — queued for `r2` homelab seed prototype)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [Radicle Heartwood 1.2–1.10.3 Sovereign P2P Git Forge](./radicle-heartwood-12-to-110-2025-2026-sovereign-p2p-git-cobs-iana-port-and-garden-2026.md)
  - [Syncthing v2.0+ SQLite Backend & 3-Connection BEP](./syncthing-v2-2025-2026-sqlite-backend-3-connection-bep-and-rolling-hash-removal-2026.md)
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)

## Research Questions for `r2`

1. **Agent Patch Exchange**: Compare publishing autonomous agent patch series as signed Radicle `1.10+` Patch COBs on a homelab seed node vs. immutable Google Drive `r3` patch bundles.
2. **Radicle CI on NixOS**: Prototype Lars Wirzenius's Radicle CI runner on a NixOS homelab node to auto-check incoming Patch COBs.
3. **COB Schema Forward-Compatibility**: Document node upgrade hygiene to avoid `1.2.1`-style forward-compatibility patch visibility mismatches.
