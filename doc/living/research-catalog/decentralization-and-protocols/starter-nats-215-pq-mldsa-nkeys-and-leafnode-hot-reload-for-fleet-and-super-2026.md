# Starter Draft: NATS `2.15` Post-Quantum ML-DSA NKeys & Leafnode Hot-Reload for `fleet` and `super`

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b049`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [NATS Server `2.14`–`2.15` Refresh](./nats-server-214-to-215-2026-refresh-fast-batch-publish-server-scheduling-leafnode-reload-safe-stream-moves-and-pq-mldsa-2026.md)

## Goal

Upgrade `fleet` and `super` NATS topologies from `2.11`/`2.12` to `2.15.4+` ahead of the January 15, 2027 `N`-only patch policy while leveraging leafnode hot-reload and dual-key post-quantum ML-DSA auth migration.

## Rollout Plan

1. **Calendarized Upgrade Path**: Move clusters to `2.15.4+` (passing through JetStream API level 4 validation) and update `nats.js` / Rust clients to pick up TLS downgrade/IP-verification hardening (`#503`–`#517`).
2. **Dynamic Leafnode Remotes**: Replace restart-heavy leafnode config swaps on `fleet` edge/homelab nodes with `2.14+` config hot-reload.
3. **Dual-Key PQ Migration**: Enable `allowed_algorithms` with dual Ed25519 + ML-DSA NKeys and X-Wing auth callouts (`#9004`), monitoring `varz` (`key_algorithms`) and `idz` (`alt_ids`) until all leafnodes rotate without changing account identities.
4. **Telemetry Downsampling**: Use ADR-51 server schedules with `Nats-TTL` and UTC/pinned host `tzdata` to downsample edge telemetry streams before cloud replication.
