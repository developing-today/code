# DRBD 9.3 Variable-Granularity Out-of-Sync Bitmaps & Resync-Without-Replication Protocol

- **Slug**: `drbd93-variable-bitmap-resync-protocol`
- **Category**: `protocols-standards`
- **Lane**: `lane-4 (databases-authz-infra)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [DRBD 9.3, LINBIT LINSTOR 1.33 & Kubernetes CSI 1.10+](../software-tools/drbd-93-linstor-133-csi-resync-architecture.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## Overview

Released in November 2025, **DRBD 9.3** introduced two protocol-level changes to LINBIT's replicated block storage engine: **configurable out-of-sync bitmap granularity** (lifting the 25-year fixed 4 KiB-per-bit rule, with mixed-granularity peer negotiation) and **resync without replication** as the default recovery mode.

## Initial Verified Findings (Late 2026)

- **Heterogeneous Bitmap Negotiation**: Nodes configured with different bitmap block sizes can still replicate and resync cleanly across the same DRBD resource, enabling rolling migrations on large NVMe volumes.
- **Resync Without Replication**: By suspending live write replication to a lagging peer while the resync cursor sweeps dirty bitmap extents, DRBD 9.3 reduces foreground I/O latency spikes and shortens total resync duration for most workloads (vendor-reported by LINBIT; independent tail-latency benchmarks queued).

## Open Questions for Deep Research (`r2`)

1. Measure p99 foreground write latency and total resync time on NVMe Gen4/Gen5 clusters comparing DRBD 9.2 (classic resync) vs. DRBD 9.3 (resync without replication) across 4 KiB, 64 KiB, and 1 MiB bitmap granularities.
2. Quantify the temporary durability window (RPO impact) if the active primary fails mid-resync under resync-without-replication vs. classic dual-stream resync.

## Primary Links

- [LINBIT Blog — Exciting New DRBD Features (Nov 2025)](https://linbit.com/blog/exciting-new-drbd-features/)
