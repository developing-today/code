# Super · first capacity run

[Node 24 Fleet log](https://github.com/dezren39/fleet/actions/runs/50295134191) at 2b81d4b05a2f on 18 December 2026. One Linux runner, Node 24.24.0 and one temporary SQLite file per case. An integer edge has a sequence, source and destination. This deliberately compact fixture does not model a full ID object or a hosted room. The run had two unit failures and one Miniflare setup failure outside the benchmark. All three benchmark cases completed their independent assertions.

|       Edges |    File bytes | Load + index seconds | Rows/s including index | Page p50 / p95 / p99, ms | Two hops p50 / p95 / p99, ms |
| ----------: | ------------: | -------------------: | ---------------------: | ------------------------ | ---------------------------- |
|   1,000,000 |    32,018,432 |                0.801 |              1,248,914 | 0.0315 / 0.0530 / 0.0739 | 0.0379 / 0.0564 / 0.0834     |
|  10,000,000 |   356,237,312 |                8.910 |              1,122,386 | 0.0346 / 0.0539 / 0.0707 | 0.0414 / 0.0543 / 0.0701     |
| 100,000,000 | 3,890,450,432 |              100.229 |                997,713 | 0.0360 / 0.0653 / 0.0818 | 0.0441 / 0.0570 / 0.0686     |

Each test reads 1,000 exclusive-cursor pages and 1,000 ordered two-hop pages of 25 results. Arithmetic oracles check every result. The query planner uses a covering index. The 100M result includes 54.114 seconds of loading. Peak RSS was 257,580 KiB for the third process. This measures a read-optimized bulk load without competing writers or network latency.

## Native pack file experiment

Each pass stored 64 MiB in 265 ID packs with an in-memory transport, verified all 256 leaves in sequence and checked 256 distinct 40-byte ranges. The third pass reached 14.13 MB/s writing and 21.70 MB/s reading. Verified range latency was 11.667 ms p50, 11.987 ms p95 and 14.949 ms p99. See #27692 for the follow-up. The root digest and unrounded measurements are in [the run records](capacity.json).

## Next checks

- #27667 covers a billion edges per file. Provision space for a database around 40 GB by linear extrapolation, plus temporary sort files and recovery space. Measure actual bytes per row, page splits, write amplification, crash recovery and skew. Compare delta-coded immutable segments plus a smaller mutable head with the current covering index.
- Independently split by namespace and source prefix. Track hot vertices with secondary time partitions. Use a read watermark for fan-out pagination, merge sorted results with a bounded heap and reject stale authorization on every page. Confirm the same arithmetic oracle across shards before testing object graphs.
- Require separate results for authenticated concurrent graph reads and writes, D1/R2 requests, room subscriptions, eviction, cross-region failover and egress cost. No global throughput conclusion follows from these figures. See [storage design](history.md) for device and cluster considerations.
