# Research Supplement: Ceph `CRUSH` (SC 2006) -- Decentralized Placement & Failure Domains

- **Batch**: `21513-b126` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A166`-`A168`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the decentralized pseudorandom data-placement algorithm, hierarchical cluster map, and failure-domain replica separation policies from [CRUSH: Controlled, Scalable, Decentralized Placement of Replicated Data (Weil, Brandt, Miller & Maltzahn, SC 2006)](https://ceph.com/assets/pdfs/weil-crush-sc06.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Eliminating Central Placement Directories

- **Algorithmic Lookup vs Metadata Table**: Traditional petabyte-scale storage systems either maintain a centralized allocation table (creating a metadata bottleneck) or greedily place new objects on underutilized nodes (leading to long-term imbalance as hardware ages and is replaced).
- **Deterministic Pseudorandom Mapping**: `CRUSH` (Controlled Replication Under Scalable Hashing) computes object-to-device placement deterministically from an input key (e.g., placement group ID), a compact **cluster map** (devices + hierarchical buckets), and user-defined placement rules -- enabling any client or storage daemon to locate replicas independently without querying a central directory.

### 2.2 Hierarchical Failure Domains & Weighted Buckets

- **Cluster Map Hierarchy**: The cluster map organizes heterogeneous storage devices (weighted by capacity/performance) into nested physical or logical **buckets** (e.g., hosts, racks, rows, power domains, rooms).
- **Failure-Domain Separation**: Placement rules traverse the hierarchy top-down (selecting distinct racks, then distinct hosts, then OSDs) so replicas or erasure-coded shards are guaranteed to land across independent failure domains while preserving statistically uniform utilization proportional to device weights and minimizing data movement when devices are added or fail.

## 3. Architecture & Operational Guardrails

| Hazard                                                          | Root Cause                                                                                                 | Guardrail                                                                                                                      |
| --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| Correlated multi-replica data loss on single rack/power failure | Defining flat CRUSH rules that select OSDs without traversing host/rack failure-domain buckets             | Express placement rules across explicit physical failure domains (`rack` -> `host` -> `osd`) matching real datacenter topology |
| Cascading backfill storms during simultaneous node flaps        | Marking transiently rebooting nodes permanently `out` immediately, triggering cluster-wide CRUSH remapping | Apply debounce timers before reweighting failed OSDs and throttle backfill/recovery concurrency                                |
| Uneven disk fill ratios on heterogeneous fleets                 | Assigning uniform CRUSH weights to drives of different capacities                                          | Weight each storage device proportionally to its usable capacity and monitor placement-group variance                          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [CRUSH: Controlled, Scalable, Decentralized Placement of Replicated Data (Weil et al., SC 2006) -- Ceph PDF](https://ceph.com/assets/pdfs/weil-crush-sc06.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Correlated multi-replica data loss on single rack/power failure | Defining flat CRUSH rules that select OSDs without traversing host/rack failure-domain buckets | Express placement rules across explicit physical failure domains (`rack` -> `host` -> `osd`) matching real datacenter topology |
  | Cascading backfill storms during simultaneous node flaps | Marking transiently rebooting nodes permanently `out` immediately, triggering cluster-wide CRUSH remapping | Apply debounce timers before reweighting failed OSDs and throttle backfill/recovery concurrency |
  | Uneven disk fill ratios on heterogeneous fleets | Assigning uniform CRUSH weights to drives of different capacities | Weight each storage device proportionally to its usable capacity and monitor placement-group variance |
