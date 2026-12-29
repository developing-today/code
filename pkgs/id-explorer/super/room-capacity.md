# Super · room capacity experiment

Issues #27659 and #27667. The benchmark targets one official SQLite-backed SuperWorld. The fixed admission cap is 96 sockets. This is a configuration choice. The sustainable active population is an open measurement question.

## Run on Fleet

From pkgs/id-explorer, use the same Wrangler, Miniflare and esbuild installation as websocket.mjs. No browser is needed.

```sh
mkdir -p ../../target/fleet-output
node --test super/world.test.mjs
node super/measure-room.mjs --legacy > ../../target/fleet-output/room-legacy.json
node super/measure-room.mjs > ../../target/fleet-output/room-batched.json
node super/measure-room.mjs --group > ../../target/fleet-output/room-grouped.json
```

The default run negotiates motion frames. `--legacy` omits that capability on every socket. `--group` also requests grouped commits with motion frames. The only requests are in-process Miniflare dispatches to a temporary workerd instance. It bundles the real world module, makes random disposable guests with no account, uses a fresh storage directory and removes it at exit. There is no hosted binding, service token, configurable target or real user data. Keep the final JSON, revision and Fleet URL together. Treat any nonzero exit as incomplete. Timing results require a successful run.

## Why batch

The initial room-capacity.json run observed 681.515 ms p95 for peer delivery at 96 simultaneous movers. All 16 measured bursts exceeded the 150 ms interval. The server sent 145,920 individual peer messages totaling 28,586,640 UTF-8 bytes. This includes the cost of the local simulator and Node receiver. Run all three modes on the same runner before attributing any speedup to batching.

The server counts distinct movers within a rolling 1,500 ms window (`ACTIVE_MOVER_WINDOW_MS = 1500`). With fewer than four sockets (`FRAME_MIN_SOCKETS = 4`) or four active movers (`ACTIVE_MOVER_THRESHOLD = 4`), it forwards accepted movement immediately when no frame is pending. Otherwise the target window is currently 5 ms for both 4–31 movers and 32 or more (`ADAPTIVE_FRAME_MIN_MS = 5`, `FRAME_MS = 5` in `world.mjs`). Reaching the 96-entry threshold (`LIMIT = 96`) drains a frame early. Scheduling and fanout can still take longer than the target. Numeric `hi.batch=1` lets a receiver accept grouped frames. Legacy receivers continue to get ordered individual poses.

The default path persists each move before queueing fanout. In the separately negotiated `hi.commit=1` mode, a busy room can wait up to a nominal 2 ms (`COMMIT_MS = 2`) to group up to 96 moves (`COMMIT_LIMIT = 96`) into one SQLite transaction, chunking each multi-row `events` and coalesced `anchors` statement to at most 16 rows (`COMMIT_CHUNK = 16`). This wait counts toward the frame target (`max(0, targetMs - COMMIT_MS)`), and a committed burst of at least 16 players emits immediately instead of re-arming the remaining 3 ms fanout timer. The server bypasses commit grouping for sparse activity (`< 4` sockets or `< 4` active movers). Each frame retains repeated movements in acceptance order. The server reads active attachments afresh at flush, encodes a shared `{type:"poses",players:[...]}` once and omits any self-only frame. Receivers discard their own id in mixed frames. Nothing from private mail, raw input or server attachments enters the frame.

Admission, welcome after identity resolution, correction, leave and non-motion events drain the queue first. The timer keeps the instance active during the short window. An early drain clears it and a stale callback cannot drain a newer frame. A process crash can still lose undelivered peer updates. The next welcome reconstructs current positions from live attachments and durable anchors. There is no durable per-observer delivery queue. Each accepted trace remains in the existing rolling event history under its existing retention policy.

## Workload and oracles

A single room grows from 8 to 32 to 96 distinct clients. Every arrival must receive a welcome with all previous guests at their accepted coordinates. Every previous guest must see that arrival. At 96, a 97th handshake must receive HTTP 503 and a deliberately impossible movement must elicit a correction at the prior sequence and position. The next ordinary update must succeed.

Each tier starts with one all-mover warm-up burst. The original `single` result rotates one sender per burst across eight clients. All recent movers can still count toward the 1,500 ms adaptive batching window. After 1,700 ms without a move, `sustained` measures 16 bursts from the same guest. The benchmark checks the observed quiet interval and number of distinct senders. Compare these series separately when assessing the sparse bypass (#27744). A second warm-up precedes 16 synchronized bursts with everyone moving. One guest advances one pixel per update along the clear reception aisle. Each accepted move must produce exactly one authoritative acknowledgment at the correct sequence and position, plus one position event to every other visitor. Each recipient checks the next expected coordinate for each sender independently. A duplicate cannot stand in for another guest's missing receipt. Unexpected packets, corrections, disconnects and missing receipts fail the run.

| Guests | Moves per all-mover burst | Peer deliveries per burst | Peer deliveries over 16 bursts | Peer deliveries/s at target cadence |
| -----: | ------------------------: | ------------------------: | -----------------------------: | ----------------------------------: |
|      8 |                         8 |                        56 |                            896 |                               373.3 |
|     32 |                        32 |                       992 |                         15,872 |                             6,613.3 |
|     96 |                        96 |                     9,120 |                        145,920 |                              60,800 |

The last column is arithmetic for a 150 ms update interval. It is not an observed rate. The test waits for all receipts and enforces a minimum interval before issuing the next burst. A slow burst reduces achieved load. This bounds the queue and avoids catch-up storms. It also hides the backlog that fixed-rate senders might create. Record that limitation with any throughput claim.

## How to read the JSON

All latencies are monotonic milliseconds observed by Node on the runner. Counts under 1 and 10 ms accompany nearest-rank p50, p95, p99 and maximum. Both the eight rotating and 16 sustained sender observations are small descriptive samples. Report sample counts and repeat runs before comparing tail performance.

- `incrementalAdmissionMs` measures each new admission through full membership visibility. It includes cold startup for the first guest. Later tiers count only newly added visitors.
- `authorityAck` measures send to the sender's receipt after server validation and SQLite transaction. This can precede fanout.
- `peerFrames` counts received WebSocket messages carrying motion. `peerDeliveries` counts actual updates to other clients. In the original report these numbers coincided. Compare throughput using `peerDeliveriesPerSecond` and check `deliveriesPerFrame`, `maxPeerFrameBytes` and `selfRecords` for overhead. All deliveries in a shared message take the same arrival timestamp after JSON parsing.
- `peerDelivery` measures one received pose per destination. `slowestPeerPerMove` counts only the final observer per move. `allReceiptsPerMove` also waits for the sender's acknowledgment.
- `allReceiptsPerBurst` measures the full group from the start of the first send loop. `burstsOverInterval` counts cases taking longer than 150 ms. Report this alongside achieved throughput.
- Rates use the entire paced window including the final cooldown. Byte counts use the actual UTF-8 JSON payload once per message, including any self entries and delimiters. Outbound Mbps includes peer events and acknowledgments. It excludes upgrades, WebSocket framing, TLS, packet overhead, retransmits and database traffic.

## Next experiments

Require all 145,920 distinct peer receipts at 96 guests and all 1,536 authoritative acknowledgments. Track the 150 ms burst budget and compare p95 to 68.1515 ms for a tenfold reduction, then to 10 ms. A 5 ms timer alone can exceed the 1 ms target for sparse moves. Compare adaptive bypass after idle periods with a shorter frame window under sustained movement. Shared frames reduce messages and per-socket work, but payload growth with all-to-all delivery remains quadratic. Test subscription groups before expanding capacity.

Compare single-mover and all-mover tails before deciding where to optimize. A slow single sender calls for timing SQLite commits, attachment deserialization and dispatch independently. A widening gap under synchronized movement calls for spatial subscriptions, coalesced updates, a per-viewer delivery budget and one encoded snapshot per group. Measure local processing under 10 ms, then under 1 ms, separately from cross-region propagation and browser rendering. Keep reliable ordered fixture and chat events separate from replaceable motion snapshots.

Ten times the current socket cap means 960 connected visitors. Broadcasting every move to everyone would require 920,640 peer deliveries per synchronized burst, about 6.14 million per second at 150 ms intervals. First try reducing work within one authority by caching live membership, batching nearby changes, and keeping an infrequent coarse position feed for the warehouse map. Compare this with separate regional fanout gateways consuming ordered room deltas while one owner serializes each shared object. Before raising admission limits, run an isolated fixed-rate test with bounded outstanding traffic, sustained joins and departures, slow readers, region failure and reconnect storms. Verify egress cost, recovery, rate limiting, memory and a live frame budget on representative devices. This local guest test cannot establish those properties.

## Implementation surface

- **`super/world.mjs`**: Exports `SuperWorld`, `superRequest(request, env, identity, opts = {})`, `SPRINT_MAX_SPEED` (`390`), chat helpers (`CHAT_CHANNELS`, `canHearMessage`, `parseChatChannel`), validation/state helpers (`safe`, `allowedEdit`, `validateTrace`, `trimChessHistory`, `rallyTurn`, `destination`), and fixture/control helpers (`occluderMap`, `obstacleMap`, `controls`). Alongside the batching and commit constants above (`ACTIVE_MOVER_WINDOW_MS = 1500`, `ACTIVE_MOVER_THRESHOLD = 4`, `FRAME_MS = 5`, `ADAPTIVE_FRAME_MIN_MS = 5`, `FRAME_MIN_SOCKETS = 4`, `LIMIT = 96`, `COMMIT_MS = 2`, `COMMIT_LIMIT = 96`, `COMMIT_CHUNK = 16`), the room enforces AOI bounds `MAX_AOI_RADIUS = 8192`, `MAX_AOI_SPAN = 16384`, and `MAX_INTEREST_BYTES = 256`.
- **`super/measure-room.mjs`**: Enforces `Usage: node super/measure-room.mjs [--legacy|--group]` and emits a JSON report with `protocol`, `overflowStatus` (`503` with body `'Full'` on the 97th socket), `rejectedMovePreservedAnchor`, and `levels[]` entries (`guests`, `incrementalAdmissionMs`, `single`, `quietElapsedMs`, `sustained`, `all`). Each series object reports `rounds`, `writersPerBurst`, `distinctWriters`, `moves`, `peerFrames`, `peerDeliveries`, `selfRecords`, `maxPeerFrameBytes`, `deliveriesPerFrame`, `ackFrames`, `windowMs`, `peerDeliveriesPerSecond`, `movesPerSecond`, `peerFramesPerSecond`, `outboundMbitPerSecond`, `jsonBytes` (`input`, `ack`, `peers`), `milliseconds` (`authorityAck`, `peerDelivery`, `slowestPeerPerMove`, `allReceiptsPerMove`, `allReceiptsPerBurst`), and `burstsOverInterval`.
