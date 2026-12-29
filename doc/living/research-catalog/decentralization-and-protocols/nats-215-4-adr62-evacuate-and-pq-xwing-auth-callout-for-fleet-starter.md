---
title: "NATS 2.15.4 ADR-62 Node Evacuation & PQ ML-DSA / X-Wing Auth Callout for `Fleet` (Starter)"
lane: "decentralization-and-protocols"
batch: "lane2-b061"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
---

# NATS 2.15.4 ADR-62 Node Evacuation & PQ ML-DSA / X-Wing Auth Callout for `Fleet` (Starter)

> **Status**: `r1` starter draft seeded from [NATS Server 2.15 (`v2.15.4`, Dec 2026) Refresh](./nats-215-4-dec-2026-adr62-desired-state-adr63-backups-and-pq-xwing-refresh-2026.md).

## Goal

Design the `Fleet` and `Super` upgrade runbook from NATS `2.14.7+` to **`v2.15.4`**, integrating:

1. **ADR-62 evacuate endpoints** into Talos/Kubernetes and XCP-ng host-drain hooks.
2. **Dual-key ML-DSA NKeys + X-Wing auth callout** migration without breaking existing Ed25519 leafnodes (building on [NATS 2.15 PQ ML-DSA Starter](./starter-nats-215-pq-mldsa-nkeys-and-leafnode-hot-reload-for-fleet-and-super-2026.md)).
3. **ADR-63 Stream Backup v2** for ephemeral/memory JetStream state snapshots and live `js_ack_fc_v2` rollout via config reload (`#8999`).

## Open Design Questions

- Audit all `$JS.ACK.*` subject imports/exports across `Fleet` accounts before enabling `js_ack_fc_v2` (default in `2.16`).
- Verify `default_max_consumers: 1000` headroom on high-fanout telemetry streams.
