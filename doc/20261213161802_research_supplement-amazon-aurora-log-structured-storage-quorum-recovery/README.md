# Research Supplement: Amazon Aurora -- Log-Structured Storage, Quorums & Recovery

- **Batch**: `21513-b117` (`code-producer-seat`)
- **Track / Cells**: Track A (`A154`-`A156`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the "log is the database" cloud-native relational storage architecture, 6-way quorum design, and redo-only crash recovery described in [Amazon Aurora: Design Considerations for High Throughput Cloud-Native Relational Databases (Verbitski et al., SIGMOD 2017)](https://pages.cs.wisc.edu/~yxy/cs764-f20/papers/aurora-sigmod-17.pdf) and [Amazon Aurora Design Considerations -- All Things Distributed](https://www.allthingsdistributed.com/2017/05/amazon-aurora-design-considerations.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 "The Log Is the Database" & Compute-Storage Decoupling

- **Redo-Only Network I/O**: Aurora decouples the SQL query/transaction compute engine from a service-oriented, multi-tenant, self-healing distributed storage tier. Instead of shipping full modified data pages, doublewrite buffers, and checkpoints across the network, the database head writes only **redo log records** to storage.
- **Storage-Side Page Materialization**: Storage nodes asynchronously apply incoming redo log records to materialize data pages on demand or in the background, shifting heavy I/O amplification and garbage collection out of the database compute node.

### 2.2 6-Way 3-AZ Quorums (`Vw = 4`, `Vr = 3`) & Fast Recovery

- **AZ+1 Fault Tolerance**: Data is segmented into protection groups replicated **6 ways across 3 Availability Zones** (2 copies per AZ). Writes require a write quorum of **`Vw = 4/6`** and reads require a read quorum of **`Vr = 3/6`** (`Vw + Vr > 6`), allowing Aurora to:
  - Tolerate an **entire AZ outage plus one additional node failure (AZ+1 = 3 nodes)** without losing data or read availability.
  - Tolerate an **entire AZ outage (2 nodes)** without losing write availability.
- **Normal-Path Read Optimization**: Because the compute node tracks the Volume Durable LSN (VDL) and per-segment durability points, ordinary reads do not execute full 3-node read quorums; the database head reads a single storage node known to be current at the requested LSN and uses quorum reads primarily during recovery.
- **Instantaneous / Bounded Recovery**: Traditional ARIES checkpoint-replay bottlenecks are eliminated because redo log application is continuously performed in parallel across distributed storage nodes rather than replayed serially on the compute head at startup.

## 3. Architecture & Operational Guardrails

| Hazard                                                             | Root Cause                                                                                 | Guardrail                                                                                                           |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------- |
| Misapplying 3-node (`2/3`) quorum intuition to multi-AZ durability | A 3-replica quorum loses write availability on a single AZ outage + 1 maintenance reboot   | Use 6-way 3-AZ (`Vw=4/6`, `Vr=3/6`) or equivalent failure-domain-aware quorums when AZ+1 durability is required     |
| Network saturation from full-page writes in disaggregated storage  | Shipping 8 KiB/16 KiB dirty pages + WAL + doublewrite buffers over the network             | Push page materialization into the storage tier and transmit compact redo log records only                          |
| Read-path tail latency amplification                               | Issuing full quorum reads on every cache miss even when durable LSN state is already known | Track segment durability watermarks on the compute head to serve normal-path reads from a single up-to-date replica |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Amazon Aurora: Design Considerations for High Throughput Cloud-Native Relational Databases (Verbitski et al., SIGMOD 2017)](https://pages.cs.wisc.edu/~yxy/cs764-f20/papers/aurora-sigmod-17.pdf)
- [Amazon Aurora Design Considerations -- All Things Distributed](https://www.allthingsdistributed.com/2017/05/amazon-aurora-design-considerations.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Misapplying 3-node (`2/3`) quorum intuition to multi-AZ durability | A 3-replica quorum loses write availability on a single AZ outage + 1 maintenance reboot | Use 6-way 3-AZ (`Vw=4/6`, `Vr=3/6`) or equivalent failure-domain-aware quorums when AZ+1 durability is required |
  | Network saturation from full-page writes in disaggregated storage | Shipping 8 KiB/16 KiB dirty pages + WAL + doublewrite buffers over the network | Push page materialization into the storage tier and transmit compact redo log records only |
  | Read-path tail latency amplification | Issuing full quorum reads on every cache miss even when durable LSN state is already known | Track segment durability watermarks on the compute head to serve normal-path reads from a single up-to-date replica |
