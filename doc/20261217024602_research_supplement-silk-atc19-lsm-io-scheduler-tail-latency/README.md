# Research Supplement: SILK (USENIX ATC 2019) -- LSM-Tree I/O Scheduling for Tail Latency

- **Batch**: `21513-b279` (`Track A`, cells `A370`-`A372`)
- **Primary Source**: Oana Balmau, Florin Dinu, Willy Zwaenepoel, Karan Gupta, Ravishankar Chandhiramoorthi, and Diego Didona, _SILK: Preventing Latency Spikes in Log-Structured Merge Key-Value Stores_, USENIX ATC 2019, pp. 753-766 (`https://files.usenix.org/s3fs-public/cdn/atc19-balmau.pdf`)
- **Scope**: Additive, docs-only systems-architecture reference covering the root causes of LSM-tree tail-latency spikes and the three scheduling mechanisms introduced by SILK.

## 1. Root Causes of LSM-Tree Tail-Latency Spikes

Log-Structured Merge (LSM) key-value stores such as RocksDB absorb writes in an in-memory buffer (`Cm`), flush `Cm` to disk level `L0` (which permits overlapping key ranges across SSTables), and run background compactions to merge lower levels into higher levels. Balmau et al. demonstrate that throughput-oriented tuning (such as static background rate limits) does not eliminate 99th-percentile (`p99`) latency spikes and can postpone then amplify them.

Client write stalls occur when `Cm` fills up and cannot accept new updates, which in turn queues reads behind stalled writes. Two internal-operation failure modes drive `Cm` exhaustion:

1. **`L0` saturation**: Slow `L0 -> L1` compactions let `L0` reach its maximum SSTable threshold (e.g., 10 SSTables), pausing flushes from `Cm` until `L0` drains.
2. **Bandwidth starvation of flushes**: Multiple concurrent higher-level compactions (for example, 7 parallel `L1 -> L2` compactions) monopolize storage I/O bandwidth, starving active flushes long enough for `Cm` to fill.

## 2. The SILK I/O Scheduler: Three Core Techniques

Implemented inside a RocksDB-derived engine, SILK replaces uncoordinated background thread pools with an LSM-aware I/O scheduler built on three mechanisms:

| Mechanism                          | Scheduling Rule                                                                                                                  | Latency Effect                                                                                              |
| :--------------------------------- | :------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------- |
| Opportunistic bandwidth allocation | Allocate unused I/O bandwidth to internal operations during low client-load valleys rather than imposing a rigid low static cap. | Drains compaction debt ahead of load bursts so compactions do not pile up during peak traffic.              |
| Level-based prioritization         | Prioritize flushes and low-level compactions (`L0 -> L1`) ahead of higher-level compactions (`L1 -> L2` and above).              | Keeps `Cm` and `L0` clear, preventing write stalls from propagating to foreground clients.                  |
| Compaction preemption              | Pause long-running lower-priority (higher-level) compactions whenever a higher-priority flush or `L0 -> L1` compaction arrives.  | Immediately reclaims I/O bandwidth and worker slots without waiting for multi-second compactions to finish. |

## 3. Empirical Results and Design Trade-Offs

- **Tail-latency reduction**: Across both a Nutanix production metadata workload and synthetic YCSB write-heavy benchmarks, SILK achieves up to two orders of magnitude lower 99th-percentile latency than baseline RocksDB and TRIAD without significant regressions in average throughput or other metrics.
- **Static rate-limiting pitfall**: Bounding internal I/O to fixed caps (50, 75, or 90 MB/s in the paper's evaluation) only defers the onset of spikes (e.g., ~900-1,000 s) before accumulated compaction debt triggers severe stalls.
- **Implementation coupling**: Integrating fine-grained preemption and bandwidth accounting inside RocksDB requires modifying core compaction and scheduling internals, highlighting the value of explicit foreground/background I/O separation in storage engine design.

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It captures published USENIX ATC 2019 architectural findings for storage-engine research without modifying repository code or claiming compiled verification.

- **Primary Source**: Oana Balmau, Florin Dinu, Willy Zwaenepoel, Karan Gupta, Ravishankar Chandhiramoorthi, and Diego Didona, _SILK: Preventing Latency Spikes in Log-Structured Merge Key-Value Stores_, USENIX ATC 2019, pp. 753-766 (`https://files.usenix.org/s3fs-public/cdn/atc19-balmau.pdf`)
  | Mechanism | Scheduling Rule | Latency Effect |
  | :--- | :--- | :--- |
  | Opportunistic bandwidth allocation | Allocate unused I/O bandwidth to internal operations during low client-load valleys rather than imposing a rigid low static cap. | Drains compaction debt ahead of load bursts so compactions do not pile up during peak traffic. |
  | Level-based prioritization | Prioritize flushes and low-level compactions (`L0 -> L1`) ahead of higher-level compactions (`L1 -> L2` and above). | Keeps `Cm` and `L0` clear, preventing write stalls from propagating to foreground clients. |
  | Compaction preemption | Pause long-running lower-priority (higher-level) compactions whenever a higher-priority flush or `L0 -> L1` compaction arrives. | Immediately reclaims I/O bandwidth and worker slots without waiting for multi-second compactions to finish. |
