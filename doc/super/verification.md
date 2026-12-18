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
