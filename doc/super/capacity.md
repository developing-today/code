# Super capacity and latency budgets

December 18, 2026 · [Measurements](verification.md) · [Requirements](status.md) · #27667 · #27689 · #27718

## Where to spend the next millisecond

The [public check](https://github.com/developing-today-forks/fleet/actions/runs/50315885067) at ba4024aedd65 measured 1,417 ms to an acknowledged desktop view and 832 ms for the phone viewport. These are two cold navigations from a remote runner. The [recovery run](https://github.com/dezren39/fleet/actions/runs/50312830747) measured a 206.9 ms phone first frame with an artificial 120 ms module delay. Use separate clocks for first visible frame, first local interaction, authoritative admission and the first peer update.

| Target                                                             | Implementation to compare                                                                                                    | Guard against misleading results                                                                                                     |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| Warm local response below 1 ms                                     | Reuse decoded sprites, local spatial indexes and fixed-size input queues. Compare linear scan against a stable spatial grid. | Time predicted state separately from paint. A 60 Hz display has a 16.67 ms frame interval.                                           |
| First useful frame below 140 ms desktop and 80 ms phone            | Prebuild the critical modules. Load cached public art and check the current profile concurrently.                            | Keep private data and shared writes locked until admission.                                                                          |
| Authoritative acknowledgement below 10 ms at p95 within one region | Place the owner near active players, batch busy writers to a deadline and allow sparse writers to bypass batching.           | Include durable storage, isolation and rejected actions. Check the slowest participant.                                              |
| Chat receipt below 10 ms on one host                               | Instrument submission, append, fanout, delivery and paint separately.                                                        | [104–124 ms](https://github.com/developing-today/code/issues/27795) included automation overhead. Use a listener instead of polling. |
| Wide-area play                                                     | Predict movement locally, reconcile to acknowledged input sequences and route deltas through nearby gateways.                | Report physical round trips and correction sizes per region. Sub-millisecond local apply does not imply global commit.               |

## Cost of a crowded floor

[Room trial](room-batch.json) with 96 moving guests and 16 bursts over 2.51142 s. The Worker sent 145,920 peer updates in 3,071 frames and 1,536 direct acknowledgements. Input used 186,736 bytes and total output used 25,493,816 bytes of JSON. The measured 81.21 Mbit/s would amount to 36.5 GB per hour before transport overhead if sustained. Measure idle time, room density and actual contract rates before assigning a monthly cost.

| Assumed constant workload                         | Peer updates per second | Approximate JSON egress |
| ------------------------------------------------- | ----------------------: | ----------------------: |
| 96 movers, 95 recipients, every 150 ms            |                  60,800 |             84.8 Mbit/s |
| 960 movers, 959 recipients, every 150 ms          |               6,137,600 |             8.56 Gbit/s |
| 960 movers, average 24 recipients, every 150 ms   |                 153,600 |              214 Mbit/s |
| 9,600 movers, average 24 recipients, every 150 ms |               1,536,000 |             2.14 Gbit/s |

Estimates use 25,434,424 observed peer bytes divided by 145,920 peer updates. Recalculate at each density. Separate a reliable sequence of goals, gate changes and durable game edits from replaceable poses. An interest filter must not hide a decisive event. Resume from a snapshot boundary and replace skipped poses with a current pose.

At 96 movers producing 60 inputs/s, forwarding each input separately means 5,760 incoming messages/s. Packing six or three inputs per message gives 960 or 1,920 messages/s at 10 or 20 Hz. This does not remove the cost of validating each input. Compare the three modes using the same trace and count accepted messages, rows written, visible lag, active duration per object, memory, storage, replicas and egress per jurisdiction. Price each unit using the current contract after allowances. Account separately for replay retention. Hibernation can help between bursts when no timers or work keep an object awake.

## From microcontrollers to clusters

Proposed profiles follow. The public room still uses its browser protocol and refuses socket 97. Wire negotiation and physical-device evidence remain open.

| Client          | Starting budget or placement                                                                                                                                      | Verification                                                                                                                                                                                          |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Microcontroller | 32 KiB app state, two 1 KiB buffers and a 64-entry input ring. Fetch one verified low-resolution tile at a time. Use an authenticated gateway.                    | Measure stack, TLS and codec overhead separately. Refuse oversized payloads. Resume a partial block. Reuse [room text](../../pkgs/id-explorer/super/room-text.md) vocabulary.                         |
| Phone           | Keep one aisle plus neighbors. Decode on demand, evict by bytes and keep receipts separate. Target 60 Hz with a 30 Hz fallback.                                   | Exercise thermal throttling, tab eviction, offline upgrades, low storage, one-handed reach and a physical screen reader.                                                                              |
| Gaming PC       | Keep a larger replica with interpolation and shared ID-keyed assets. Instance repeated cabinets and simplify distant lights.                                      | Measure p99 frame time, GPU allocation and synchronization. Compare scoring and collisions to a low-effects client.                                                                                   |
| Regional host   | Give each contested object one writer. Fan out through read gateways. Map immutable graph segments into shared read-only memory keyed by root and privacy domain. | Transfer a busy court with a pinned cursor. Test a signed checkpoint after partition and exactly one winner of conflicting edits.                                                                     |
| Global cluster  | Use GPU pools for visibility, rendering and batch simulation with deterministic checks at authority boundaries. Replicate verified blocks into regional caches.   | A 1 Tbit/s link transports at most 125 GB/s before overhead. Budget retransmission, failover and control traffic. Exercise remote memory latency, cross-rack congestion and regional data boundaries. |

Keep one official hotel. Distribute reads before splitting players. Tenant binding selects the account boundary, world ID isolates rooms, game/ruleset/season co-locates ranking updates, grid cells hold neighboring warehouse fixtures and jurisdiction precedes digest routing for public data. Use an owner, generation and increasing revision per contested object. Never transfer a player silently to another world.

## Growth criteria

For 1B score properties compare one larger host against 16 and 256 directory partitions. Keep full digests. Pin the ranking generation, snapshot the moving board, catch up a per-board change log and switch ownership with a conditional update. Refuse stale writes and retain old views until cursor expiry. Test missing copies, corruption, abort, loss of a coordinator and restart under concurrent writes. Track #27807, #27811 and #27817.

Rehearse 2, 8, 32 and 96 guests in an isolated deployment. Test 960 and 9,600 after accounting for projected fanout. Include slow readers, idle connections, reconnect storms and a busy doorway. Capture p50, p95, p99, bytes, wakeups, backlog, lost and reordered messages and duplicates with a fixed offered load. Roll back on private disclosure, divergence, missing durable actions or a budget violation. Keep admission unchanged until host, clients and cost pass together.

## Compact graph retest on December 18

[Single file](https://github.com/dezren39/fleet/actions/runs/50426961455) and [ten files](https://github.com/developing-today-forks/fleet/actions/runs/50427845018) used the same code at 33a3f7fd with Node 24.24.0 on different Fleet hosts. Both measured local SQLite. Neither measured Cloudflare network or production throughput. See #27811.

- [One file](bench/graph-capacity.json) held 100,050,000 objects including hub edges. It took 248.55 seconds to build and index at 402,538 rows/s. At 184.1 bytes per row it occupied 17.151 GiB, above the project’s 10 GB D1 budget. Feed p99 in milliseconds was 0.939 for recent, 0.634 for forum, 0.084 for mine and 1.096 for target. Compact mode omits two-hop and full-text search measurements.
- [Ten files](bench/graph-shards.json) held 10 million base rows apiece plus synthetic edges and averaged 1.648 GiB each. Sequential construction took 367.65 seconds. Room reads took 0.266, 0.356 and 0.656 ms at p50, p95 and p99. Merging recent activity took 2.553, 4.151 and 13.411 ms. The fixture reuses IDs across shards. It cannot prove global identity or count unique visitors. The merge loop caps samples at 40, so a single slow call can dominate the tail.

Repeat on Fleet from pkgs/id-explorer with dependencies installed and at least 32 GB scratch for these runs.

```sh
node --test test/graph-scale-miniflare.test.mjs test/graph-pbt-mbt.test.mjs
node test/graph-scale-bench.mjs --tiers 100000000 --compact-all --skip-sharded-100m --skip-media --skip-tiny --skip-churn --samples 50
node test/graph-scale-bench.mjs --tiers 10000000 --shards 10 --compact-all --skip-media --skip-tiny --skip-churn --samples 50
```

For a billion objects compare one dedicated volume with 100 partitions of ten million each. Allow about 184 GB at the observed single-file density before headroom, replicas and additional indexes. Try integer local keys with a digest dictionary and selective indexes. Test disjoint IDs and skew, a lost shard and a stale directory. To reduce merge p99 below 10 ms, maintain ordered per-shard heads by generation, then compare a shared incremental top-K against direct fanout for sub-millisecond cached reads. Check cursor continuity and freshness under simultaneous writes before serving cached results.
