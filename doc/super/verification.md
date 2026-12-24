# Super · verification log

18 December 2026 · [Acceptance ledger](README.md) · [Epic #27657](https://github.com/developing-today/code/issues/27657) · [Player and developer guide](../../pkgs/id-explorer/super/guide.md)

The test labels below match the assertions in the linked runs. Module-level design notes written before verification can still say pending. Only a later check for the same behavior supersedes an earlier result. A green row does not close the surrounding epic.

## Mainline checkpoints

| Revision                                                      | Evidence                                                                                                         | What passed                                                                                                                      |
| ------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| [#27672](https://github.com/developing-today/code/pull/27672) | ec33ab2216b9                                                                                                     | Plan, integration targets and drawing walkthrough                                                                                |
| [#27676](https://github.com/developing-today/code/pull/27676) | [9817f64e50ad · Node 24 and workerd](https://github.com/developing-today-forks/fleet/actions/runs/50296786304)   | 69 assertions grouped as tests, no skips, two visitors and an isolated SQLite restart                                            |
| [#27694](https://github.com/developing-today/code/pull/27694) | [4b7b129e192d · interaction authority](https://github.com/developing-today-forks/fleet/actions/runs/50297481482) | 71 tests, remote fridge refusal, two users walk to cards, one winner and one stale edit, position and deck survive a new process |

[Chromium walkthrough and 15 captures](https://github.com/dezren39/fleet/actions/runs/50296255482) includes the starting desk, corridor, machine banks, menu, cabinet, private run replay, pool, and map. The original browser jobs used an offline hotel and a simulated socket for the trip. The workerd jobs above used real sockets with scripted clients. Exercise the actual client and server together as a separate requirement.

## Checked behavior

- [x] #27658 · A 22 px body reaches the interactable floor from the desk and stays outside the annex. A run-jump cannot land on tables. Desktop, portrait 390 × 844 and landscape 844 × 390 captures exist. [Portrait reception](screenshots/super-portrait.png)
- [x] #27659 · Reject the wrong origin, enforce room and gate interlocks, reject jumps in the trace, exchange chat, observe the other socket, compare revisions, restore the winning projection and return an empty peer list after restart.
- [x] #27660 · Validate signed input and overflow, reject missing stations, find known games at their primary addresses, register a station, cancel travel, refuse offline transit, return to saved stops and present a single long-distance warning. Browser journey reached 101. 2. and returned.
- [x] #27661 · Check cue impact, rail reflection, respot, bounded replay and rack positions. Starting chess node counts 20, 400 and 8,902. Test mate, castling, en passant and promotion. [Backroom](screenshots/super-backroom.png)
- [x] #27662 · Check the clock, sound attenuation across a wall, fading drinks, ground rebounds, airborne escape, drag, goal tests and closure interlocks. Sound quality still requires listening on devices.
- [x] #27663 · 24 distinct selections, two six-machine banks then three four-machine banks. Cover catalog route families and self-launch exclusion. Browser entered Rally. [Arcade](screenshots/super-arcade.png)
- [x] #27664 · Capture and recompute Rally play. Detect tampering, distinguish single steps and pause, check cursor seeks, isolate profiles, verify signed page rejection and suppress partial backup receipts. Pool is excluded from the board.
- [x] #27665 · Exercise the offline client, frozen peer cache, offline trace and refusal recovery model. No blanket guarantee that another app has cached its own runtime.
- [x] #27667 · [Capacity and reproducible limits](../../pkgs/id-explorer/super/capacity.md) for 1M, 10M and 100M synthetic integer edges. Pack ranges and cold vs warm reads below.
- [x] #27668 · Check recipe availability across 256 subsets of rooms, festival palettes, track lengths, damaged caches and failed storage. No economy or permissions inference.

## Reading a 40-byte range from a 64 MiB ID pack tree

[Range benchmark](https://github.com/developing-today-forks/fleet/actions/runs/50296786304) · [Follow-up #27692](https://github.com/developing-today/code/issues/27692) · Node 24.24.0 · Single process, in-memory backing transport, deterministic data. All times are milliseconds. Baseline and warm use 256 reads. Churn uses 128 cross-page reads with four available pages.

| Leaf size | Baseline p50 / p95 / p99 | Warm p50 / p95 / p99        | Churn p95 | Warm resident bytes |
| --------- | ------------------------ | --------------------------- | --------: | ------------------: |
| 256 KiB   | 11.898 / 12.368 / 14.310 | 0.00372 / 0.00854 / 0.02755 |    25.961 |          16,777,216 |
| 8 KiB     | 0.953 / 1.397 / 1.567    | 0.00180 / 0.00230 / 0.00472 |     2.501 |           2,097,152 |

Small leaves reduce p95 during churn by 10.38×. Eight KiB leaves cost 1,024 pulls on the first pass against 192 with large leaves. Next compare cold upper-manifest caching with batched range fetches, including revoked reads and a nonrepeating source, before changing the graph default. The workerd ping in the authority run had p50 0.277 ms and p95 0.484 ms over 16 local socket echoes. This excludes remote transport, UI rendering and edited state.

## Remaining evidence

- **Rendering and access** · Test assistive input, zoom, motion and music on actual Android devices. Check all chairs, the desk mouse and cable, sounds through adjoining rooms and alternate event layouts.
- **Public world** · Validate abuse reporting, bans, independent accounts, every offline tick, online certificate and reconnect paths, and workload limits. A socket cap of 96 is a guard. It is not demonstrated capacity. The event window holds 65,536 plus up to 511 pending prune. A pose is a sample, not a full physics replay. See [authority](../../pkgs/id-explorer/super/sync.md) and [contact model](../../pkgs/id-explorer/super/proximity.md).
- **Games** · Test every individual cabinet for input and completion, offline behavior, live viewing and recording. A catalog listing is only a route. Test two competing edits on each fixture and adjudicate competitive moves before issuing rewards.
- **Scale** · Measure cold geographic reads, recovery and tenancy on hosted infrastructure. The billion-edge extrapolation requires a separate experiment. Verify replication, revocation, disk budgets, write skew and cost.
- **Operations** · Mail, trade, official roles, event scheduling, actor-managed instances and their access controls remain separate requirements. No NPC has been added. Prove a rollback preserving stored rooms before declaring the release checklist complete.

## Court and graph milestone · #27698

Delivered at ef09fd212c1c. [83 passing tests, Worker restart and native feed](https://github.com/dezren39/fleet/actions/runs/50298139524) and [integrated browser run](https://github.com/dezren39/fleet/actions/runs/50298125497) at 02a606340852. See [the full machine record](native-feed.json).

- [x] #27659 and #27660 · Two independent Chromium guests connected over actual WebSockets to isolated workerd. Chat, gesture, walk to warehouse, return trip, identity after reload, shortcut and departure passed. The run observed 112 peer poses, 115 acknowledgments and four trip packets. These are test observations, not throughput figures.
- [x] #27661 and #27662 · Mobile pool targeting and storage failure cases, light preferences, mixer settings and weather tests pass. Visual and audio judgments on phones remain open.
- [x] #27664 · Workerd rejects forged control ownership and recomputes team scores. SQLite reconstruction checks an opted-in authenticated turn under a modeled identity. Public opt-in requires a signed-in account. A production signed-in score was not submitted.
- [x] #27667 · 250,000 actions generated 1,000,031 native ID objects, 500,031 blobs and 500,000 publication refs. Bulk loading took 41.88 s, followed by 3.92 s of index work and 0.497 s for an optional projection. Single SQLite file, 1,551,732,736 bytes including the 26,501,120-byte projection. Bulk load used relaxed durability. Do not generalize this throughput to durable online writes. [Scope and execution](../../pkgs/id-explorer/super/native-feed.md) · [10× follow-up #27703](https://github.com/developing-today/code/issues/27703)

| Query         | Samples | p50 ms | p95 ms | p99 ms |
| ------------- | ------: | -----: | -----: | -----: |
| recent before |     100 | 0.6403 | 0.7956 | 1.4605 |
| mine before   |     100 | 0.7675 | 0.9398 | 1.0607 |
| target before |     100 | 0.7345 | 1.0051 | 1.6263 |
| incoming      |     200 | 0.3335 | 0.4217 | 0.7791 |
| intersection  |     200 | 0.5184 | 0.6788 | 1.0542 |
| projected     |     200 | 0.2162 | 0.2792 | 0.5620 |
| recent after  |     100 | 0.6300 | 0.6874 | 1.6346 |
| mine after    |     100 | 0.7777 | 1.0929 | 1.6408 |
| target after  |     100 | 0.7304 | 0.9832 | 1.6225 |

The optional index improved actor and target intersection p95 by 2.43×. Measure the migration cost, hot keys and concurrent writes before enabling a new index in production.

## Replays and rotation · #27705

Merged at 83dcfd97e11e. [117 tests and Worker restart](https://github.com/developing-today-forks/fleet/actions/runs/50299594457) and [two-browser check](https://github.com/developing-today-forks/fleet/actions/runs/50299629566) at 1d1f24249113.

- [x] #27682 · Empty-room compare-and-swap and bounded usage window, stable front bank, no duplicate selections, persisted lineup. Rotation runs during a permitted shutter closure. There is no unattended operating schedule.
- [x] #27699 · Both trips included a receipt for the observer. Tests cover late arrivals, reduced motion, interrupted transit and validation in progress. The online browser received 114 peer poses, 117 acknowledgments and four trip packets.
- [x] #27700 · A signed-in user can withdraw their own entry. The authority checks the full ID before broadcasting a trophy. No public prize or identity guarantee.
- [x] #27664 · Solo trail lifecycle and privacy models. Timeline coverage is broader than full replay coverage. See [the host guide](../../pkgs/id-explorer/player/run-trail.md).

## Room load · #27659 and #27667

[Measurement run](https://github.com/developing-today-forks/fleet/actions/runs/50300421728) at aecb195ab8c4. [Raw timings](room-capacity.json) · [Reproduction](../../pkgs/id-explorer/super/room-capacity.md). The same run passed 125 tests including the authenticated graph filter, card consent, isolated inbox, 30-day expiration, game simulation and cache ownership. Disposable workerd, SQLite and Node clients on one Linux runner. An extra admission was refused at 96. The room rejected an impossible move without changing the stored anchor.

| Guests | One mover ack p95 ms | All movers ack p95 ms | Peer delivery p95 ms | Entire burst p95 ms | Missed 150 ms intervals |
| -----: | -------------------: | --------------------: | -------------------: | ------------------: | ----------------------: |
|      8 |                2.638 |                 9.818 |                9.493 |              13.137 |                  0 / 16 |
|     32 |                3.791 |                61.773 |               61.580 |              71.727 |                  0 / 16 |
|     96 |                8.632 |               683.928 |              681.515 |             976.905 |                 16 / 16 |

All ordered deliveries arrived, but the full-room test missed every timing target. This is a paced loopback test that waits for the slowest receipt before proceeding. It does not simulate an incoming queue growing without bound. The same UI can draw at 60 Hz locally while peers are almost a second behind. Verify client prediction and real network traffic separately.

## Public deliveries and follow-up evidence · 18 December

[Item-by-item review](status.md) · [Acceptance tests](granular-breakdown.md) · [Play Super](https://id-launchpad.developing-today.workers.dev/try/super/)

The release workflow gates publication on built web assets. The container job can finish separately. Compare the [active revision](https://id-launchpad.developing-today.workers.dev/version) before assuming a merged feature is public.

| Scope                       | Revision and evidence                                                                                                                                                  | Result                                                                                                                                                                                                                                                                                                   |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| First public release        | [fdefaf338770](https://github.com/developing-today/code/actions/runs/50297208106) and [live browser probe](https://github.com/dezren39/fleet/actions/runs/50302133491) | Two distinct guest sessions saw one another, the first observed the second leave and the second reloaded offline. Verified CSP, MIME types, guest listing, a rendered hotel and 426 on a non-upgrade request. No production chat, scores, mail or edited fixtures.                                       |
| Scored court                | [ef09fd212c1c](https://github.com/developing-today/code/actions/runs/50298860855)                                                                                      | Publisher and public revision check succeeded. Separate from exercising a signed-in competition.                                                                                                                                                                                                         |
| Rotation and routes         | [83dcfd97e11e](https://github.com/developing-today/code/actions/runs/50300184070)                                                                                      | Checked publisher and live revision.                                                                                                                                                                                                                                                                     |
| Cabinet recordings and mail | [#27716 Chromium](https://github.com/dezren39/fleet/actions/runs/50301548900)                                                                                          | 113 checks, Bricks manual vs live progression, review, restart and deletion. Replay of Rally and Lanterns and pool interaction. The earlier fixture omitted the audio module. The corrected server retains an explicit allowlist. Postcard tests use isolated accounts.                                  |
| Delivery batching           | [#27727 Worker and benchmark](https://github.com/developing-today-forks/fleet/actions/runs/50301882035)                                                                | 127 tests and an isolated SQLite restart. Watchers can receive several poses in order while legacy peers receive each individually.                                                                                                                                                                      |
| Identity and return         | [#27738 full route](https://github.com/developing-today-forks/fleet/actions/runs/50303108737)                                                                          | 117 tests. First-connection scope, keeping recovery pending across three sockets, a warehouse kick and adjacent note windows. Two local Chromium sessions reached the warehouse, made the outbound and return trip, restored the saved stop and observed departure. 112 peer poses, 115 acknowledgments. |

### Public cold requests and early loading

The first live runner reported 182 ms for HTML, 156 ms for the entry module, 175 ms for the service worker, 178 ms for CSS, 357 ms for the catalog and 14 ms for a refused non-upgrade request. These were individual sequential probes. A browser can overlap those requests. The [startup test](https://github.com/dezren39/fleet/actions/runs/50303423835) deliberately delayed the entry module by 120 ms. The browser made one private catalog request. On the phone viewport the request started at 25 ms, the module finished at 156.5 ms and first draw finished at 195.9 ms. On desktop those times were 13.3, 157 and 189.2 ms. The wider job failed at Garden because its shared plot has a separate API and canvas. The startup assertions passed. See #27731 and #27743. Measure warm and cold end-user delays before attributing a production gain.

### Room throughput

[One paired experiment](https://github.com/developing-today-forks/fleet/actions/runs/50301882035) in isolated workerd. Sixteen synchronized bursts, 96 movers and a minimum interval of 150 ms. Each mode received 1,536 acknowledgments and 145,920 ordered updates. A 5 ms grouping window applies only to ordinary poses.

| Protocol                   | Peer frames | Updates/s |  Ack p50 / p95 ms | Peer p95 ms | Burst p95 ms | Bursts >150 ms |
| -------------------------- | ----------: | --------: | ----------------: | ----------: | -----------: | -------------: |
| [Legacy](room-legacy.json) |     145,920 |    23,970 | 232.164 / 365.149 |     364.343 |      407.798 |             16 |
| [Batched](room-batch.json) |       3,071 |    58,103 |  34.572 / 200.374 |     234.257 |      248.347 |              1 |

[Repeated SQLite experiment](https://github.com/dezren39/fleet/actions/runs/50303420836) on another runner. Both sides batch deliveries. The optional protocol also groups up to 16 distinct movers into one transaction with a 2 ms timer. The following four samples ran in order, each with 16 full-room bursts. Each delivered all 145,920 updates within the burst budgets at 96. A smaller eight-person group trial had one burst over budget. A single slow burst represents 6.25% of the samples and can dominate p95. Compare treatments within a runner, and avoid treating a fast paced run as a sustainable arrival rate.

| Mode                       | Single mover median ms | 96 movers ack p50 / p95 ms | All receipts p95 ms |
| -------------------------- | ---------------------: | -------------------------: | ------------------: |
| [Control 1](control1.json) |                  1.603 |            32.437 / 50.109 |              83.377 |
| [Group 1](group1.json)     |                  4.803 |            10.614 / 33.947 |              58.229 |
| [Group 2](group2.json)     |                  4.676 |            11.289 / 34.807 |              54.115 |
| [Control 2](control2.json) |                  1.482 |            32.248 / 48.838 |              84.245 |

Keep group commits off in ordinary clients. The lone sender pays for a timer that gains nothing. #27744 tracks a sparse bypass and further fault injection. #27718 tracks admission, egress and fixed-rate backpressure. A 96-socket ceiling is still in force.

### Four million native descriptors

[Graph trial](https://github.com/developing-today-forks/fleet/actions/runs/50303662168) · [raw measurements and query plans](native4.json) · #27746. One fresh SQLite file contained 4,000,031 ID objects, 2,000,031 blobs, a million events and two million publication references. The relaxed bulk rebuild took 248.52 s plus 16.74 s for indexes. The 6,206,263,296-byte file included a 106,348,544-byte extra index. Over 500 intersection reads, p95 fell from 0.651 ms to 0.310 ms with that index. Incoming links measured 0.416 ms p95. Actor-only reverse pages reached 1.003 ms p95 and 3.724 ms p99.

This test excludes durable ingestion, HTTP, authentication and full-text indexing. At this mix, allow about 15.5 GB for 10M, 62 GB for 40M or 155 GB for 100M descriptors before journaling, temporary space and replication. Those are estimates. Compare smaller binary keys with interning and denser posting lists in one file against 10 or 25 partitions with stable merge cursors. Verify revocations, crash recovery, byte budgets and read amplification before raising any cap. A 100M integer edge case does not certify a 100M native object store.

### Cabinet and recovery checks

The [corrected browser sweep](https://github.com/dezren39/fleet/actions/runs/50304677816) on 05bd0c95 verified the launch surfaces of all 24 initial selections. Rally and Lanterns were played in the hotel. Nineteen external player games rendered, including a ready Garden plot with a read-only API. Three additional live games loaded their shells with outbound sessions disabled. The harness checked a manual tick specifically on Bricks. This exercise excludes ranked competition, multiplayer quality and end-to-end completion of every external title.

[First offline trial](https://github.com/developing-today-forks/fleet/actions/runs/50304965732) and [follow-up](https://github.com/dezren39/fleet/actions/runs/50305384797) exercised a two-game fixture staged using the candidate player and release generator. Starting from Switchback, Chromium anonymously fetched a collection, disconnected, opened Bricks in a frame, stepped it once, confirmed storage isolation, reconnected and removed only the collection. The second run also observed two guests and exercised the reception feedback destination without posting. No real support message, mail or feedback was sent.

Both jobs had separate unit test failures. #27757 covers a mock that reused one owner's storage for another. The second build's movement driver overwrote its own step wrapper and a simulated map retained a search string after recreating the panel. Keep those runs visible when interpreting later checks.

### Shared table and motion regression

[Final #27754 runner](https://github.com/dezren39/fleet/actions/runs/50306333721) at d9fd3f24 passed 155 tests, no skips. The Worker accepted two visitors and exercised chat, spectator state, a revision race, invalid motion, departure and SQLite restart. Sixteen ping/pong samples in the local process had 0.227 ms median and 0.280 ms p95. Those figures exclude database work and transport across the public network. The merge reached main as [ba4024ae](https://github.com/developing-today/code/pull/27754).

The [earlier failing revision](https://github.com/dezren39/fleet/actions/runs/50306059020) had 147 of 155 checks. The last eight failures were in the movement and search fixtures tracked by #27761. The replacement preserves the wrapper with its explicit object collection and clears the fake search field when the map is rebuilt. The layout test now models separate browser stores.

[Production #27716](https://github.com/developing-today/code/actions/runs/50302110507) served 08953eb22d89 when checked at 13:43 UTC. This establishes the hosted revision. The mail tests still use isolated identities.

### Server station receipts

[Station Chromium and Worker trial](https://github.com/dezren39/fleet/actions/runs/50307318808) on a5e7dfb0. Six new registration tests including cold restart, account separation, legacy rescue, eviction and a fresh device passed. Two guests saw 116 peer poses and 119 acknowledgments on the way to and from 101,2. The desktop route covered Rally, Lanterns and pool. The phone check covered two orientations. An anonymous cabinet collection download was verified again. See [protocol and recovery limits](../../pkgs/id-explorer/super/registration.md).

One of 180 tests failed. The cache cleanup fixture still expected shell 6 to survive the migration to 7. Correct the test alongside future version changes and assert the unrelated player, store and journal caches survive. See #27706. No account access, form submission or production fixture edits are part of this test.

The [corrected migration](https://github.com/dezren39/fleet/actions/runs/50307822648) at 1df8c6f5 passed all 180 tests without skips. The extra benchmark command in the same job failed before running because its graph codec needed npm dependencies. [#27764](https://github.com/developing-today/code/pull/27764) merged at 318b1e78. The newer fixture enumerates historical cache names from the active version.

### Motion, identity and backroom routes

[First integrated trial of #27751 and #27769](https://github.com/dezren39/fleet/actions/runs/50308112306) at 00875667 passed 197 tests, the SQLite restart and the two-visitor browser trip with 117 peer poses, 120 acknowledgments and four trip packets. Both the anonymous cabinet collection and the assisted flight to 101,2 worked. Guests exchanged chat, a wave, a dance and a sticker. These were loopback tests. Two chat actions reached the peer in 120 and 110 ms including Playwright input and browser scheduling. The previous two readings were 203 and 265 ms. Use #27710 and instrument pointer event, WebSocket send, accept, broadcast and first paint independently before comparing against a 10 ms goal. A local echo can hide transport time but cannot stand in for acceptance.

Two other browser guests drew from the same deck, edited and racked the pool table, played a shot, then sat on opposite sides of a chess table and played e4 and e5 across a flip. The desktop guest next tried to walk through that table. It stopped near (507,1490). The kitchen test timed out. #27771 routes both players along the west aisle instead. No collision or server check was relaxed.

[Phone chat and sticker](screenshots/super-online-sticker.png) · [Flipped chess position](screenshots/super-props-chess.png) · [Shared billiards](screenshots/super-props-break.png) · [Nearby motion review](screenshots/super-nearby.png)

### December 23 warehouse and backroom checks

[Warehouse run at 7a5eb656](https://github.com/dezren39/fleet/actions/runs/51286705095) passed 177 Node checks and both Chromium routes. The browser walked east of the reception partition, then north to the warehouse and through the map to 101, 2 and back. The route using a simulated socket checked the saved shortcut and drew a kickable ball on a detached canvas near the west wall. It recorded a rebound at x = −1088. The server suite separately checked the same visitor kicking on either side of y = 220. Two Chromium profiles on local workerd saw 340 peer poses, 343 acknowledgments and four journey phases. Only two peer poses carried a trip receipt. Node tests exercised late joins, interruptions and rejected movement.

[Route benchmark](bench/route-cost.mjs) measured 120 walks per destination in Chromium 153 at 390 × 844 on the Fleet host. The latency samples are the worst steering step in each walk. The retained heap estimate covers an active request after garbage collection, sharing one warm world across 64 requests. It excludes temporary grids and native memory.

| Destination           |      p95 |     p99 | Retained V8 bytes per request |
| --------------------- | -------: | ------: | ----------------------------: |
| Reception to shop     |  0.77 ms |  0.8 ms |                         2,879 |
| Warehouse, 23,040 px  | 0.065 ms | 0.09 ms |                         1,722 |
| Warehouse, 230,400 px |   0.4 ms | 0.61 ms |                         1,695 |

#27935 still needs a physical phone run and longer validated offline histories. Test the same routes on the device, record peak memory during a section change and verify recovery after a mid-walk disconnect. Extended walks currently stop on disconnect.

[Backroom run at d3fd250c](https://github.com/dezren39/fleet/actions/runs/51287461574) exercises two independent Chromium guests on desktop and portrait 390 × 844 against the local SQLite-backed Worker. Both guests received each of 13 revisions once, covering cards (2), pool (5), chess and checkers (4), and fridge (2). The guests approach the table from opposite sides, switch to checkers and back without losing the chess game, then walk west around the table to reach the fridge. The desktop guest reloads and checks all saved fixture values and revisions. The guests take turns in the computer chair. The monitor stays dark while the desktop guest presses all 71 keys and the mouse, and the portrait guest enlarges the keyboard.

The [floor suite at 05486db6](https://github.com/dezren39/fleet/actions/runs/51287369523) passed 91 checks, including the active chess position after e4, both colors of crowned and ordinary checkers, switching back to chess and a legacy flipped game.

The first successful route opened pool with X on both displays. The [touch trace](https://github.com/dezren39/fleet/actions/runs/51288966744) reproduced an unintended shot in portrait. One tap at (329, 775) released over Play, opened the dialog and generated a click at the same coordinates on Strike. Both guests received a shot at 85% power.

[Touch verification](https://github.com/dezren39/fleet/actions/runs/51289701880) at 8ba15526 repeated that route with the on-screen action button. The button now cancels the extra browser click for touches it handles. Neither profile sent a pool write or received a revision before the first edit. Touch editing, racking and the subsequent deliberate shot still produced exactly five matching pool revisions. The trials used local servers and emulated displays. Production and physical devices require separate verification.

Run the following on Fleet from `pkgs/id-explorer` with Node 24, package dependencies and `CHROME_BIN` set to the Playwright Chromium executable.

```sh
node --test super/{world,walk,warehouse,tube,floor,atmosphere,backroom,registration,movement,shell-cache,touch}.test.mjs super/table*.test.mjs
node super/travel-smoke.mjs
node super/online-smoke.mjs
node super/prop-smoke.mjs
node super/phone-smoke.mjs
node ../../doc/super/bench/route-cost.mjs
```

### Durable graph baseline

[Runner and workload](https://github.com/dezren39/fleet/actions/runs/50308177257) · [raw data](durable-baseline.json) · [method](../../pkgs/id-explorer/super/native-durable.md) · #27763

SQLite 3.54.1, Node 24.24.0, WAL, synchronous FULL, production search triggers, local synthetic POST requests through graphResponse. In 69.67 s the trial completed 59,392 publications with 237,632 objects and 118,848 blobs. It reopened a 561,930,240-byte file, verified the latest post, checked row counts and passed quick_check. No D1, R2, network transit, identity provider, competing writer or simulated power cut is in this measurement.

| Writer configuration    | Events/s | Complete group p95 ms | Complete group p99 ms |
| ----------------------- | -------: | --------------------: | --------------------: |
| 1 event, writer alone   |    663.9 |                 1.681 |                13.172 |
| 32 events, writer alone |    975.8 |                84.256 |                87.387 |
| 1 event, two readers    |    598.4 |                 2.419 |                14.252 |
| 32 events, two readers  |    842.1 |                56.765 |                89.079 |

The 32-event groups trade slower acknowledgments for higher throughput. Keep commits individual in the live path. Test adaptive groups with both a byte ceiling and a one-millisecond maximum wait, then compare ten partitioned writers against one writer at ten times this load. Include the 140.14 ms p99 of initial filling. Confirm crash recovery, nonce retries, index costs and cost per million events.

Two reader threads compared the primary with the sealed projection at the same watermark while the writer continued. Rows below are read service times.

| Source and activity | Samples | p50 ms | p95 ms | p99 ms | Over 1 ms |
| ------------------- | ------: | -----: | -----: | -----: | --------: |
| primary · hot       |    9310 |  0.562 |  0.820 |  1.227 |       220 |
| sealed · hot        |    9310 |  0.108 |  0.176 |  0.299 |         2 |
| primary · tail      |    9310 |  0.560 |  0.917 |  1.565 |       344 |
| sealed · tail       |    9310 |  0.111 |  0.187 |  0.484 |         3 |
| primary · dense     |    9310 |  0.715 |  1.098 |  1.676 |       862 |
| sealed · dense      |    9310 |  0.273 |  0.417 |  0.815 |        37 |
| primary · sparse    |    9310 |  0.245 |  0.451 |  0.987 |        93 |
| sealed · sparse     |    9310 |  0.202 |  0.329 |  0.493 |        23 |
| primary · absent    |    9310 |  0.158 |  0.280 |  0.532 |        49 |
| sealed · absent     |    9310 |  0.149 |  0.264 |  0.298 |         4 |

The [first candidate query trial](https://github.com/developing-today-forks/fleet/actions/runs/50308879570) passed 11 tests including 288 boundary cases. It encountered SQLite 261 during the second concurrent smoke round, before the timing trial. See #27774. The next harness arms both connections in order before releasing the shared barrier.

[Production #27727](https://github.com/developing-today/code/actions/runs/50302415922) served 2d36b652cfa6 at 13:53 UTC. Verify subsequent publications separately.

### Two-player kitchen, desk and block controls

[Second walkthrough](https://github.com/dezren39/fleet/actions/runs/50309264989) at df0e78b9 passed 198 tests without skips. Both Chromium profiles negotiated matching revisions for cards (2), pool (5), chess (3) and fridge (2). Participants also checked an empty fridge after reload, a dry tap, the unplugged monitor, the ball mouse, all 71 keyboard buttons and the enlarged phone keyboard. The guest report boundary held. A saved room block persisted after a fresh page, and chat delivery resumed after unblocking.

[CRT and physical keys](screenshots/super-props-computer.png) · [Phone keyboard](screenshots/super-props-keyboard.png) · [Fridge](screenshots/super-props-fridge.png) · [Test script](../../pkgs/id-explorer/super/prop-smoke.mjs)

The generated cabinet's node test passed. Its separate mobile browser test found that a queued input during pause recorded correctly but the highlight waited for a tick. #27776 requires immediate visual feedback without advancing the live state. Check the pending input separately from the last simulated lane. The optional offline cabinet and both Super travel paths passed again.

Room blocks stop chat delivery both ways. Other people can still see the blocker. Reports are private and expire after seven days. There is no staff notification. Keyboard and screen-reader checks still need hardware coverage. See [room controls](../../pkgs/id-explorer/super/safety.md).

### Cross-run comparison for #27770

[Second runner](https://github.com/developing-today-forks/fleet/actions/runs/50309503896) · [raw data](durable-candidate.json). Eleven tests passed, including 288 boundary cases. The same 59,392 requests produced the same counts and file size, with successful reopen and quick_check. The trial took 124.55 s. This included independent workers, full-text indexing, conditional snapshot lookups and result validation.

| Query            | First isolated p95 ms | Candidate isolated p95 ms | First loaded p95 ms | Candidate loaded p95 ms |
| ---------------- | --------------------: | ------------------------: | ------------------: | ----------------------: |
| primary · hot    |                 0.642 |                     0.858 |               0.820 |                   1.133 |
| sealed · hot     |                 0.122 |                     0.170 |               0.176 |                   0.214 |
| primary · tail   |                 0.632 |                     0.714 |               0.917 |                   1.259 |
| sealed · tail    |                 0.203 |                     0.229 |               0.187 |                   0.227 |
| primary · dense  |                 0.852 |                     0.970 |               1.098 |                   1.368 |
| sealed · dense   |                 0.410 |                     0.449 |               0.417 |                   0.470 |
| primary · sparse |                 0.249 |                     0.345 |               0.451 |                   0.507 |
| sealed · sparse  |                 0.215 |                     0.310 |               0.329 |                   0.398 |
| primary · absent |                 0.155 |                     0.253 |               0.280 |                   0.341 |
| sealed · absent  |                 0.148 |                     0.237 |               0.264 |                   0.332 |

The new plan uses two bounded seeks. The older query first materializes 257 candidates. On these two runs the new measurements were higher across every row, even on the unchanged hot and tail control queries. With concurrent reads, 32-event writes reached 217.56 ms p95 on the second runner. Do not infer speedup or causality from different machines. Compare the exact queries on the same data, alternate execution order and keep any measurable regressions out of the default path.

[Final starter trial](https://github.com/developing-today-forks/fleet/actions/runs/50310262815) on 9877bad1 passed all 198 checks with no skips and a fresh end-to-end cabinet creation. The touch and keyboard run changed pace, paused, queued an input, advanced one tick, restarted, finished twelve deliveries, replayed, saved a personal result and cleared it. The starter stays local until an author deliberately integrates it into the catalog. [Five-minute guide](../../pkgs/id-explorer/super/new-cabinet.md). The hotel, chat, backroom, motion review and creator changes reached main in [#27769](https://github.com/developing-today/code/pull/27769) at 31bbdc1bc8f2. The public release and post-release guest probe require independent confirmation.

### What remains before sign-off

1. Verify a public revision that includes #27769, then repeat the independent guest probe. Use two real Android clients and an authenticated pair in an isolated environment to test camera transitions, sound, awards, discovery across profiles, private backup and restore. Record route failures and hardware frame times.
2. Add consistent replay and ranking adapters where the host can observe all gameplay. Distinguish replayable controls from externally timed actions. Protect non-game content, mail and raw text. A room event is not equivalent to a signed transcript. The replay SDK has an explicit limit of 32,768 frames and 16 MiB. Plan streaming and verified checkpoints before longer sessions.
3. Compare the candidate SQL on a single host. Extend native object counts with explicit disk guards. Keep the 96-socket admission ceiling until tests with 960 simultaneous visitors, slow consumers, replay after reconnect, multiple ingress gateways and measured costs justify an increase.
4. Leave private instances, friend policy, player trade, administration and general profile progression unclaimed. Test access revocation and recording boundaries before opening any isolated or economic activity. Maintain the official world as the default.
5. Recheck the [full breakdown](status.md), including languages, guest ABI, cross-device distribution, graph and cloud service requirements outside the hotel. Mark a bar met only when a linked check covers the whole claim.

## 18 December · Larger graphs and interrupted sessions

### Native graph, 10,000,031 objects

[Run](https://github.com/dezren39/fleet/actions/runs/50310128574) · [raw timings and plans](native10.json) · [harness #27777](https://github.com/developing-today/code/pull/27777) · #27791

One disposable SQLite file held 2,500,000 events, 10,000,031 native descriptors, 5,000,031 blobs, and 5,000,000 publication references. The loader checked 251 reconstructed packs. Loading took 852.73 s or 11,727 object rows/s before indexing. Index creation took 135.98 s. The temporary actor/target projection took 12.35 s and 265,170,944 additional bytes. The final file used 15,517,712,384 bytes. Peak process memory reached 777,540 KiB.

| Operation     | Reads | p50 ms | p95 ms | p99 ms |
| ------------- | ----: | -----: | -----: | -----: |
| recent before |   500 |  0.962 |  2.063 |  4.521 |
| mine before   |   500 |  1.421 |  5.649 |  7.234 |
| target before |   500 |  1.281 |  4.654 |  6.188 |
| incoming      |  1000 |  0.466 |  0.777 |  1.071 |
| intersection  |  1000 |  0.771 |  2.612 |  3.819 |
| projected     |  1000 |  0.314 |  0.552 |  1.006 |
| recent after  |   500 |  0.901 |  1.483 |  1.873 |
| mine after    |   500 |  1.329 |  4.747 |  5.263 |
| target after  |   500 |  1.227 |  4.007 |  5.014 |

For the intersection benchmark the extra projection cut p95 by a factor of 4.73. This alternate index is disposable. Before using an index on live data, measure build and rebuild cost, transaction overhead, drift detection and recovery from a stale index. Journal durability, text search, authentication, concurrent production writes and network delays were excluded from this run. A page read can fetch several objects. Point lookups are a separate check. The file exceeds the 10 GB planning budget. At the observed bytes per object, 100M objects would take about 155 GB before temporary space and durable logging. The runner started with 86.4 GB free.

In parallel with the compact single-shard work, split ten sealed partitions by owner and stable entity range. Place an immutable indexed segment behind its manifest. Keep a small mutable tail per owner. Use a directory generation, per-partition cursor and a deterministic tie-breaker for a merged page. Freeze one range, copy and verify its root, replay the tail, then atomically change the directory generation. Maintain the prior read path until all earlier cursors drain. Test duplicates and gaps across migration and crash boundaries. Hot rooms can use multiple read replicas without splitting player membership. These are proposed experiments.

### SQL decision

[Matched run](https://github.com/developing-today-forks/fleet/actions/runs/50311136082) · [query plans and intervals](paired.json) · [decision](../../pkgs/id-explorer/super/native-paired.md) · #27763

Both experimental query plans regressed on some workloads in the matched comparison. Keep the original production SQL. [Final rerun](https://github.com/developing-today-forks/fleet/actions/runs/50312431410) on 42a3b2517457 passed all 11 graph tests with 288 actor-window combinations, followed by a smoke run of the measurement harness. The performance decision comes from the larger matched run.

### Recovery, offline and privacy

[Recovery suite](https://github.com/dezren39/fleet/actions/runs/50312830747) on 233dff8f58d2 passed 223 checks without skips, guest chat and SQLite restart, a trip from reception to 101. 2. and back, generated cabinet, offline game collection, two phone orientations, replay, and shared props. [#27788](https://github.com/developing-today/code/pull/27788) merged at 102cc86d2579. Signed activity has a 15-minute lease with an idle renewal after 12 minutes. Older or uncooperative clients can still retain access until expiry. Pending motion now survives reload subject to device storage. Replay uploads and deletes pin revisions and leave recoverable receipts. See [account guards](../../pkgs/id-explorer/super/auth.md), [movement](../../pkgs/id-explorer/super/sync.md) and [archive recovery](../../pkgs/id-explorer/super/sdk.md).

The three scripted chat interactions took 124, 123 and 104 ms including UI automation and observation. #27795 tracks separating submit, durable write, receipt and paint. The first phone and desktop frames measured 206.9 and 209.2 ms with a deliberate 120 ms entry delay. #27731 tracks the public path.

### Local contacts, text navigation and deployment diagnostics

[Contacts and fallback](https://github.com/developing-today-forks/fleet/actions/runs/50314012169) at 79f6b33103fd passed all 228 checks. The browser read reception with the canvas context disabled, refreshed, returned focus, reopened the summary with R and used X at the desk. The guest pair saved and cleared a [local petname](screenshots/super-online-friends.png), checked the other browser and outgoing frames, then blocked, reloaded and unblocked the contact. A personal star never grants consent on another person's behalf. [Contact rules](../../pkgs/id-explorer/super/contacts.md) · [Text projection](../../pkgs/id-explorer/super/room-text.md) · [Role design](../../pkgs/id-explorer/super/roles.md).

[Release run 50305086854](https://github.com/developing-today/code/actions/runs/50305086854) failed when the Worker rejected a digest-free upload before the test transport finished sending it. [#27796](https://github.com/developing-today/code/pull/27796) exercises unread body denial through the real router, keeping full valid uploads and cross-account checks through Miniflare. [20 repetitions](https://github.com/dezren39/fleet/actions/runs/50314293321) passed. The wider Explorer and peer-view suite passed 527 tests, skipped 4 and failed none. Production storage code did not change.

### Optional rooms and disputed offline movement

[Two-identity test and full walkthrough](https://github.com/developing-today-forks/fleet/actions/runs/50315296039) on ae7a58dfa74e passed 242 checks with no skips. It tested two isolated browser profiles, actual WebSockets and SQLite storage with a local cookie issuer. In [#27799](https://github.com/developing-today/code/pull/27799) an owner named a room and created an invite. The other visitor entered and received a message. Revoking access evicted that visitor. The old link could no longer admit them. Both returned to the official hotel. Separate Worker tests covered durable restart, policy changes, owner-only metadata and allowed accounts. Inbox tests included profile unavailability, a cookie switch and a second tab. The credentials were test fixtures. Real provider login remains a separate check.

An offline browser restored six real motion samples after reload. The Worker accepted them. A second trace had enough time to travel but crossed a wall. The [warning](screenshots/super-resume-warning.png) allowed the guest to stay offline. A local shuffle and draft never reached the shared game. Accepting the [checkpoint](screenshots/super-resume-confirmed.png) discarded the draft. Only the next deliberate shuffle reached revision one. See [test procedure](../../pkgs/id-explorer/super/resume-smoke.mjs).

[Room guide](../../pkgs/id-explorer/super/places.md) · [Admission limits](../../pkgs/id-explorer/super/places-server.md) · [Cookie test scope](../../pkgs/id-explorer/super/signed-smoke.md) · #27793. One world per signed owner. A visitor needs a valid link or the owner's hotel ID with access. A public room permits anyone signed in who knows its address and is not blocked. Private rooms do not inherit the hotel's shared fixtures. The owner can review individual IDs from their local friends. Custom passwords, searchable directory, role or currency requirements and automatic membership changes remain open.

### Compact properties

[Local trial](https://github.com/dezren39/fleet/actions/runs/50315655346) at 78c448bbe25e · [raw query distributions](compact.json) · [encoding and checks](bench/compact-points.md) · [#27800](https://github.com/developing-today/code/pull/27800)

| Properties |    File bytes | Index bytes | Hit p50 ms | Hit p99 ms | Verified p99 ms | Miss p99 ms | Top p99 ms | Deep p99 ms |
| ---------: | ------------: | ----------: | ---------: | ---------: | --------------: | ----------: | ---------: | ----------: |
|  1,000,000 |   105,021,440 |  58,421,248 |     0.0208 |     0.1392 |          0.1537 |      0.0578 |     0.1041 |      0.2296 |
|  5,000,000 |   527,818,752 | 292,352,000 |     0.0212 |     0.0850 |          0.1145 |      0.0319 |     0.1007 |      0.3362 |
| 10,000,000 | 1,060,790,272 | 587,956,224 |     0.0230 |     0.0903 |          0.1053 |      0.0291 |     0.0942 |      0.2756 |

One file grew across all three checkpoints. Each had 2,000 observations per query. SQLite quick checks, full digests, reconstructed sampled graph packs and ranked cursor ordering passed after reopen. At 10M the average allocation was 106.08 bytes per property. This stores a homogeneous score property and 256 packed subjects. It omits arbitrary object shapes, admission, text search, public history, WAN and live index maintenance. It answers S3.1 and S3.2 for this workload only. It does not shrink the full native graph to the same size.

### Second public check

Cloudflare served 901ef7230b8a and then ba4024aedd65 on December 18. The [release probe at ba4024aedd65](https://github.com/developing-today-forks/fleet/actions/runs/50315885067) checked the public shell, module types, catalog, guest presence in both directions, departure and service-worker reload while offline. It made no chat posts, scores or furniture edits. Sequential requests took 429 ms for HTML, 180 ms for the entry module, 228 ms for the service worker, 233 ms for CSS, 267 ms for the directory and 77 ms for a non-upgrade 426. These are single requests from a remote runner. #27731 tracks warm and cold samples. Check the [public revision](https://id-launchpad.developing-today.workers.dev/version) separately for later merges.

### Ranked play and account isolation

[Ranked socket run](https://github.com/developing-today-forks/fleet/actions/runs/50319876251) at efb396ff9c04 · [Procedure](bench/ranked-socket.md) · [Test](bench/ranked-socket.mjs) · [#27813](https://github.com/developing-today/code/pull/27813)

Rally ran for 24,006 ms, with 1,440 ticks in 96 ordered input batches. Neither the player nor the Worker had WebRTC. The player submitted zero at release. The server credited 54 from the controls. A second socket saw three matching simulation views, the same final board and the same next turn after a fresh workerd process opened the SQLite database. In-memory test identities replaced the account lookup. This verifies a complete ranked turn in isolation. The run did not post a score to the public board.

[Account and room checks](https://github.com/developing-today-forks/fleet/actions/runs/50318074977) at 2f92352cdad8 passed 251 automated checks without skips plus browser and Worker scenarios. Confirming an account mismatch after an abnormal disconnect now locks the named room and dismisses private panels. A transient profile failure leaves offline recovery possible. The visitor rejoined on a fresh invitation. Two earlier queued builds containing #27805 were canceled before they could publish. [#27809](https://github.com/developing-today/code/pull/27809) contains both feature sets and the correction.

[Replay shelf](https://github.com/developing-today-forks/fleet/actions/runs/50316694821) at [#27803](https://github.com/developing-today/code/pull/27803) passed 242 checks and a Bricks scenario. Explicit save, watch and delete apply to one sanitized IndexedDB replay per profile and matching build. Old binary versions can leave unreachable copies until local storage is cleared. This path does not archive all apps, settings or all user activity on the server.

### Native graph and hosted storage

[Native Rust suite](https://github.com/developing-today-forks/fleet/actions/runs/50319444753) at 1281750e6049 used the pinned toolchain. The tests cover content deduplication, mismatch rejection, nine graph index cases, search parsing, two-hop queries, policy checks against a Cartesian oracle, group and world blob access and the port boundary. Rebuild tests corrupt the index deliberately, detect the damage during verification and rebuild from signed records. The public native graph modules predate this audit. A Super-specific live tag projection and bounded cross-graph intermediates remain open.

[Hosted Worker suite](https://github.com/developing-today-forks/fleet/actions/runs/50319163641) at the same commit ran 676 tests with no failures or skips. This includes the never-central schema guard, denial of a foreign blob by hash, retryable 429s, storage ceilings, migration watermarks, stale jurisdiction checks and reference rechecks before garbage collection. The hosted-worker configuration targets local testing. Tests against fixtures cannot attest to actual bucket locations or deployed tenant retention.

The [public configuration](../../pkgs/id-explorer/wrangler.launchpad.jsonc) uses a Durable Object for room state and has no Workers KV binding. Keep authoritative edits, locks and presence out of eventually consistent caches. The [graph database](../../pkgs/id-explorer/src/graph.mjs) and [tenant data plane](../../pkgs/id/hosted-worker/src/d1-bridge-store.ts) have different responsibilities from the central tenancy schema. The invariant on central metadata does not mean all D1 databases are content-free.

### One hundred million properties

[Capacity, client and latency budgets](capacity.md) · [Single-file design](bench/compact-points.md) · [Directory and movement rules](bench/striped-points.md)

| Layout                                     | Active properties | Bytes including indexes | Verified point p95 / p99 ms | First page p99 ms | Deep page p99 ms |
| ------------------------------------------ | ----------------: | ----------------------: | --------------------------: | ----------------: | ---------------: |
| [One file](compact100.json)                |       100,000,000 |          10,860,949,504 |               0.048 / 0.138 |             0.097 |            0.461 |
| [Ten files and directory](stripes10.json)  |        10,000,000 |           1,645,236,224 |               0.224 / 0.629 |             2.096 |            2.143 |
| [Ten files and directory](stripes100.json) |       100,000,000 |          16,810,377,216 |               0.705 / 1.082 |             2.846 |            7.478 |

[Single-file Fleet run](https://github.com/dezren39/fleet/actions/runs/50316373620) at 78c448bbe25e completed four checkpoints from 1M through 100M in 640.28 s. The last checkpoint sampled 2,000 observations per query and checked 100,880 rows. SQLite quick check passed. Two indexes consumed 6,115,454,976 bytes. Even this compact workload is over the 10 GB design budget. #27811 tracks index overhead and an isolated 1B experiment.

[Ten million](https://github.com/dezren39/fleet/actions/runs/50317648946) and [one hundred million](https://github.com/dezren39/fleet/actions/runs/50318330268) at 85ad8d66aa0f sampled 500 queries per class and verified 24,269 rows each. At 100M, the import took 635.66 s and indexing took 220.08 s. Each data file used less than 934 MB. The digest directory consumed 8,459,788,288 bytes. #27817 tracks splitting the directory and avoiding repeated ranking work. The global ranking verifies merged results from all shards. The one-file ranking reads a single board. The timings describe the cost of each operation and are not an isolated measure of sharding overhead.

Court 127 moved from file 7 to 8 at 10M. Court 255 moved from 5 to 6 at 100M. The previous ranking cursor stayed valid through activation, reopen and one append. The migration retained 39,062 and 390,624 duplicate rows respectively. The 100M copy, verification and publication took 6.14, 8.92 and 8.80 s. Writers were frozen globally during all three steps. #27807 tracks narrowing the freeze to the affected board and catching up from a watermark.

These are warm local reads on disposable single hosts. The ten-file coordinator uses attached SQLite files and a shared catalog. The measurements cover a homogeneous ID score property and 256 court subjects. They do not establish distributed availability, performance under contention, hosted limits or space for arbitrary graph objects. Compare the [mixed native fixture](native10.json) separately.

### Release verification

[Run 50308102057](https://github.com/developing-today/code/actions/runs/50308102057) uploaded 318b1e78c184. All 282 web IDs matched. Verification still read the preceding version after eight seconds. A later independent read at 14:48:26 UTC returned the expected revision. Subsequent release jobs from that run were skipped. [#27815](https://github.com/developing-today/code/pull/27815) changes the read-only retry window to a maximum of 127 seconds of sleeps and records elapsed time. [Ten release tests](https://github.com/dezren39/fleet/actions/runs/50320158044) exercise the publisher shell with delayed success, persistent drift, transient reads and terminal errors. The ancestry lock, ID and SHA checks are unchanged.

### Hotel acceptance pass

[23 checks](https://github.com/developing-today-forks/fleet/actions/runs/50322638192) on ac2dd6f33535 · [#27818](https://github.com/developing-today/code/pull/27818) · [floor](bench/floor-review.test.mjs) · [weather and music](bench/weather-review.md) · [arcade](bench/arcade-review.test.mjs)

The first scripted walk collided with reception at x = −700. The revised path rounds the west lamp at x = −790 and heads north. It reached and selected 24 distinct machines, tested six seats and walked through the backroom before the warehouse. Twenty-six separate walking paths check space at the cabinet sides and between rows. They do not prove simultaneous crowd clearance. A guest on either threshold prevented closure. An empty arcade rotated its listings using recent visits and fixture editorial choices. Two players completed six turns while a third watched. The server rejected the spectator's controls, replaced a submitted total of 999,999 and retained the real score across reopen.

The floor checks covered recipes, three festival themes, four hall goals, two arcade goals, cross-room ball motion, rails and furniture. Room effects were checked in eight zones at four times. The tests inspect drawing commands, drink-dependent movement and peer rendering, storm effects, jukebox and composition scheduling. They cannot establish speaker quality, player comfort or weather agreement across skewed device clocks.

[Native event library](https://github.com/dezren39/fleet/actions/runs/50322197384) at 816a30e3f7b3 passed 524 tests with two ignored. Fork evidence stayed consistent across header arrival orders. The native and tenant stores preserved the original receipt on retry and released waiting chains after reopening. The hotel does not route all activity through that signed event log.

Cloudflare served 62c3bb2dad8f at 15:12 UTC. [Public verification](https://github.com/developing-today/code/actions/runs/50314794969) passed for that revision. Some intervening uploads hit the same observation delay as #27812. See [the epic](https://github.com/developing-today/code/issues/27657) for subsequent release checks. The [account correction](https://github.com/developing-today/code/actions/runs/50318677719) and [extended verification window](https://github.com/developing-today/code/actions/runs/50320552938) have their own release runs.
