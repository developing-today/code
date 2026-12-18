# Super · room capacity experiment

Issues #27659 and #27667. The benchmark targets one official SQLite-backed SuperWorld. The fixed admission cap is 96 sockets. This is a configuration choice. The sustainable active population is an open measurement question.

## Run on Fleet

From pkgs/id-explorer, use the same Wrangler, Miniflare and esbuild installation as websocket.mjs. No browser is needed.

```sh
mkdir -p ../../target/fleet-output
node super/measure-room.mjs > ../../target/fleet-output/room-capacity.json
```

The script accepts no arguments. The only requests are in-process Miniflare dispatches to a temporary workerd instance. It bundles the real world module, makes random disposable guests with no account, uses a fresh storage directory and removes it at exit. There is no hosted binding, service token, configurable target or real user data. Keep the final JSON, revision and Fleet URL together. Treat any nonzero exit as incomplete. Timing results require a successful run.

## Workload and oracles

A single room grows from 8 to 32 to 96 distinct clients. Every arrival must receive a welcome with all previous guests at their accepted coordinates. Every previous guest must see that arrival. At 96, a 97th handshake must receive HTTP 503 and a deliberately impossible movement must elicit a correction at the prior sequence and position. The next ordinary update must succeed.

Each tier has one all-mover warm-up burst, eight single-mover bursts rotating through distinct clients, then 16 synchronized bursts with everyone moving. One guest advances one pixel per update along the clear reception aisle. Each accepted move must produce exactly one authoritative acknowledgment at the correct sequence and position, plus one position event to every other visitor. Each recipient checks the next expected coordinate for each sender independently. A duplicate cannot stand in for another guest's missing receipt. Unexpected packets, corrections, disconnects and missing receipts fail the run.

| Guests | Moves per all-mover burst | Peer frames per burst | Peer frames over 16 bursts | Peer frames/s at target cadence |
| -----: | ------------------------: | --------------------: | -------------------------: | ------------------------------: |
|      8 |                         8 |                    56 |                        896 |                           373.3 |
|     32 |                        32 |                   992 |                     15,872 |                         6,613.3 |
|     96 |                        96 |                 9,120 |                    145,920 |                          60,800 |

The last column is arithmetic for a 150 ms update interval. It is not an observed rate. The test waits for all receipts and enforces a minimum interval before issuing the next burst. A slow burst reduces achieved load. This bounds the queue and avoids catch-up storms. It also hides the backlog that fixed-rate senders might create. Record that limitation with any throughput claim.

## How to read the JSON

All latencies are monotonic milliseconds observed by Node on the runner. Counts under 1 and 10 ms accompany nearest-rank p50, p95, p99 and maximum. Single-mover percentiles from eight moves are descriptive only. Report sample counts and repeat runs before comparing tail performance.

- `incrementalAdmissionMs` measures each new admission through full membership visibility. It includes cold startup for the first guest. Later tiers count only newly added visitors.
- `authorityAck` measures send to the sender's receipt after server validation, SQLite transaction and fanout dispatch.
- `peerDelivery` measures one received pose per destination. `slowestPeerPerMove` counts only the final observer per move. `allReceiptsPerMove` also waits for the sender's acknowledgment.
- `allReceiptsPerBurst` measures the full group from the start of the first send loop. `burstsOverInterval` counts cases taking longer than 150 ms. Report this alongside achieved throughput.
- Rates use the entire paced window including the final cooldown. Byte counts are UTF-8 JSON payload bytes only. Outbound Mbps includes peer events and acknowledgments. It excludes upgrades, WebSocket framing, TLS, packet overhead, retransmits and database traffic.

## Next experiments

Compare single-mover and all-mover tails before deciding where to optimize. A slow single sender calls for timing SQLite commits, attachment deserialization and dispatch independently. A widening gap under synchronized movement calls for spatial subscriptions, coalesced updates, a per-viewer delivery budget and one encoded snapshot per group. Measure local processing under 10 ms, then under 1 ms, separately from cross-region propagation and browser rendering. Keep reliable ordered fixture and chat events separate from replaceable motion snapshots.

Ten times the current socket cap means 960 connected visitors. Broadcasting every move to everyone would require 920,640 peer deliveries per synchronized burst, about 6.14 million per second at 150 ms intervals. First try reducing work within one authority by caching live membership, batching nearby changes, and keeping an infrequent coarse position feed for the warehouse map. Compare this with separate regional fanout gateways consuming ordered room deltas while one owner serializes each shared object. Before raising admission limits, run an isolated fixed-rate test with bounded outstanding traffic, sustained joins and departures, slow readers, region failure and reconnect storms. Verify egress cost, recovery, rate limiting, memory and a live frame budget on representative devices. This local guest test cannot establish those properties.
