# Scale measurements and the remaining dependency chains

_Research snapshot of November 23, 2026. Code and issue observations refer to the cited revisions and collection times._

> **Live reconciliation (`2026-11-30T10:26:14Z`, see [Current ID issue map](current-issue-map.md)):** The historical November 23 benchmark tables below remain unchanged, while several dependency chains listed in this snapshot have since closed: `#13087` (10× run, closed `2026-11-26`), `#6377` (Web UI decoupling), hosted-worlds v1 `#10693–#10696` and `#10698`, discovery `#10705–#10709`, and jurisdiction `#3399–#3404` plus `#2285`. Remaining open work includes the `#6281 → #6304 → #6305 → #6306 → #6307` scale spine, `#13088` (100× feasibility), new hub-ceiling trackers `#15056` (256 open-worlds cap) and `#16266` (1,024 session cap), `#10697`, `#10712` (unblocked), `#5528`, `#3898 → #3899`, and `#9935`.

The [What the scale measurements establish and which experiment comes next](research-measurement.md) distinguishes the process-lifetime high-water mark from the cost of an individual phase and records the historical join-time approval boundary.

This review used main `4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a`, the GitHub REST issue census, and the linked issue comments on November 23, 2026. The benchmark values are previously recorded results. This review ran no benchmarks, approved no held work and made no production change.

> **Status update (`3a1167a3`, 2026-12-31 UTC):** On current `origin/main` (`3a1167a3`), two `4cfceaa8` source anchors in the tables below have drifted: (1) [`pkgs/id/benches/world_bench.rs`](../../benches/world_bench.rs) is 2,479 lines long (so `#L2537` is past EOF); (2) `FileJournal` batching (`JournalAckMode::Batched`, `JOURNAL_ACK_BATCH_SIZE`, `append_batch`) previously linked at `world_store.rs#L493` has been extracted into submodule [`world_store/journal_io.rs`](../../crates/id-worlds/src/world_store/journal_io.rs) (1,133 lines), alongside [`world_store/template.rs`](../../crates/id-worlds/src/world_store/template.rs).

## What the measured tiers establish

The reference laptop is a Ryzen 7 7840U with 16 threads, 123 GB RAM and NixOS. The frame profile instantiates a Territory guest with two seats and applies alternating cursor moves. It measures the time to render the resulting view and layout five times at each history length. Fuel is the corresponding dedicated call’s last measured consumption. A constant fuel value describes render work for this fixed-state shape; this workload says little about an expanding map, more visible entities, hundreds of participants or the cost of replaying the complete journal. [Benchmark implementation](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/pkgs/id/benches/world_bench.rs#L2537) · [Limits table](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/doc/2026-11-23T07-53-00Z_design_scale_perf_stress_v1/2026-11-23T07-53-00Z_design_scale_perf_stress_v1.md#L185)

| Applied input events | View fuel per call | Layout fuel per call | View time, median of 5 | Layout time, median of 5 |
| -------------------: | -----------------: | -------------------: | ---------------------: | -----------------------: |
|               10,000 |            958,616 |              958,683 |                ≈134 µs |                  ≈138 µs |
|              100,000 |            958,616 |              958,683 |                ≈128 µs |                  ≈126 µs |
|            1,000,000 |            958,616 |              958,683 |                ≈145 µs |                  ≈148 µs |

The memory profile measures baseline-relative RSS of a population of idle worlds, then active worlds with 100 events each, then one hot world. The blended value divides the process RSS increase by all successfully held worlds. The total RSS column includes the process baseline. The 10× population held 10,000 idle worlds, 1,000 active worlds and its capped hot world. Dividing total RSS by count computes a different statistic. The reported tier values are medians of five runs on the same reference machine. [Measurement code](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/pkgs/id/benches/world_bench.rs#L2423) · [Results](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/doc/2026-11-23T07-53-00Z_design_scale_perf_stress_v1/2026-11-23T07-53-00Z_design_scale_perf_stress_v1.md#L195)

| Measurement                   |                        1× |                         10× |
| ----------------------------- | ------------------------: | --------------------------: |
| Worlds actually held          |                     1,101 |                      11,001 |
| Baseline-relative blended RSS |            21,834 B/world |              18,320 B/world |
| Idle / active increments      |   11,350 / 93,593 B/world |      9,334 / 87,945 B/world |
| Hot world incremental RSS     |               3,280,896 B |                20,250,624 B |
| Hot world actually measured   | 10,000 events, 32 members | 100,000 events, 256 members |
| Final process RSS             |                 28.56 MiB |                  197.90 MiB |

The process high-water mark after journal recovery, world restore and compaction to a 64-entry checkpoint set, minus pre-operation RSS, was **5.59 MiB at 2,000 entries** and **89.34 MiB at 100,000 entries**. Fixture construction ran earlier in the same process. Each figure is a median across five runs; the measurement does not isolate the compaction phase. The memory sweep encountered no resident-set wall at the measured populations on that host. The full 10× stress program is still outstanding: join latency, sustained concurrent actors and the requested hot-world population have separate evidence requirements. The earlier 5,180 µs per sequential journal append/fsync implied about 193 unbatched appends/s per world. [#8239](https://github.com/developing-today/code/issues/8239) has since closed; current main contains a batched append path, so the earlier estimate cannot serve as the achieved throughput of that path. [Limits table](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/doc/2026-11-23T07-53-00Z_design_scale_perf_stress_v1/2026-11-23T07-53-00Z_design_scale_perf_stress_v1.md#L193) · [FileJournal batching](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/pkgs/id/crates/id-worlds/src/world_store.rs#L493)

## Hot-world fan-out by member count (cliff 1, measured 2026-12-03)

The `hot_world_sustained` workload (#18847) was swept at 64, 128
and 256 members and 20, 200 and 1,000 inputs/s, with spot checks
at 1,024 and 4,096 members, on a journaled world (`FileJournal`,
ack mode selectable through `ID_BENCH_HWS_JOURNAL_ACK_MODE`). Full
record:
[results file](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-03T20-30Z-hot-world-sustained-cliff1.md).

No cliff appeared between 64 and 4,096 members: median fan-out
grew linearly at about 0.14 µs per member per input. Under the
default batched ack mode the journal sets the p99 tail (roughly
0.4–0.6 ms at 256 members and 1,000 inputs/s), and append
throughput fell slightly short of the offered load (about 966 to
968 appends/s at 1,000 inputs/s).
Low-rate medians run higher than high-rate ones, consistent with
wake-up cost rather than load. The one wall seen in this range is
policy: senders count against the default 256-participant limit,
so a 275-sender run is refused with "world participant limit
reached". The 4,096-member runs measure receivers, so they say
nothing about active senders past that limit. These are CI-class dispatch-runner numbers, not
the reference laptop: they establish the curve's shape, not
latency commitments.

## Long-history journal replay (cliff 3, measured 2026-12-03)

The `journal_replay_long` workload (#18847) extends the replay
measurement past the 10,000-entry tier: a journal of N guest
input events restored and folded through a counting program,
with the seen count and the FNV digest of the replay stream as
the oracle. Full record:
[results file](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-03T11-20Z-journal-replay-long-cliff3.md).

Two findings. First, the cliff under default limits is an
admission wall, not a slowdown: restore charges every journal
entry against the world's logical memory budget (#557), and at
the default 64 MiB runtime ceiling a history of this shape is
refused just under 10⁶ entries (≈67 B charged per entry).
Second, past the wall — restoring under an explicitly sized
ceiling — per-entry restore cost is flat (≈8.8 µs/entry at both
10⁵ and 10⁶ entries) and per-entry replay cost is flat
(≈2.1 µs/entry); the tail-length sweep is likewise flat
(≈8.6–9.5 µs/entry). No superlinear term was observed in
restore or replay across two decades of history length. These
are debug-build numbers from a CI-class dispatch runner, not
the reference laptop: they establish the curve's shape, not
latency commitments.

## Namespace resolution by namespace size (cliff 5, measured 2026-12-04)

The `namespace_resolution` workload (#18847) resolves names in a
synthetic namespace listed by three registry layers, each the declared
winner for a third of the worlds, with every layer up and with the
first layer unreachable. Full record:
[results file](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-04T00-40Z-namespace-resolution-cliff5.md).

Resolution held the precedence oracle at every size and in both modes,
and a failed layer did not slow it. Cost is linear in namespace size:
search scans every listed entry (about 44 ns each), so a lookup takes
0.26 ms p99 at 10³ worlds, 1.6 ms at 10⁴ and 15 ms at 10⁵ on a
CI-class runner. Arbitration grows more slowly (0.9 ms at 10⁵) because
each layer's offer is found by a linear scan of its list. An index
from world id to entry, and a name index for search, would remove
both terms without changing the resolution rule. Opinion chains,
upstreams that disagree on content, and network fetch of the lists are
not measured yet.

The lookup and merge fixes landed on 2026-12-07
([results file](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-07T17-40Z-namespace-resolution-cliff5-indexed.md)).
A registry offer now binary-searches the list's world-key order, so
arbitration stays near 0.1 ms up to 10⁵ worlds. The same run found a
sharper term the first record missed: a browse, and an attributed
search even for one name, merged each world into the result by
scanning every row so far, which is quadratic (1.27 s at 3 × 10⁴
worlds). A map from world to row makes both linear (13.6 ms and
12.6 ms there, 47 ms and 30 ms at 10⁵). Search for one name is still a
scan, at about 18 ns per entry rather than 44, because it no longer
lowercases a copy of each field; only a text index would remove it.

The served registry view (behind the registry endpoint and
`id registry browse`) had its own quadratic term, fixed on 2026-12-09
([results file](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-09T19-10Z-namespace-registry-view-cliff5.md)):
it found each row's lookalikes by scanning every served row, so a
browse of 3 × 10⁴ worlds took 3.1 s. Grouping worlds by normalized
name, only for the names shown, makes it 174 ms there and 871 ms at
10⁵, while a one-name search stays at its old cost (75 ms at
3 × 10⁴).

## Blob GC safety under partition (cliff 4, measured 2026-12-06)

The `blob_gc_partition` workload (#18847) runs the real
reference-generation collector on two hosts and the backstop over a
synthetic 10 GiB blob set, with one host offline for half the run and
collector passes throughout. Full record:
[results file](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-06T11-40Z-blob-gc-partition-cliff4.md).

Blobs whose last visible reference moved to the offline host were
all lost at a grace of half the partition or less, about half at 75%,
and none at 90% or more. That is the observed threshold for this
schedule, where fences fell 350 to 450 ticks before reconnect: the
grace has to outlast the time from a fence to the late reference's
arrival. Even at those settings, the hosts that had fenced a blob
refused every late reference, and blobs survived only because the
reconnect repair resurrected them from a surviving copy. Since a
fence can fall anywhere in a partition, the conservative sizing (not
tested at its boundary here) is a grace at least as long as the
longest expected partition (media's is 30 days). Wiring the collector
to real storage needs that grace and a
resurrect-on-refused-reference path in replication. Planning costs
about 1.4 µs per candidate blob. Transfer time is modelled, not
measured.

## Graph query cost by graph size (cliff 2, measured 2026-12-07)

The `graph_query_fanout` workload (#18847) runs four query shapes
through `id_core::graph::query::run` over a generated graph of 10⁴,
10⁵ and 10⁶ assertions (out-degree 8, in-degree skewed toward one hot
object). It uses the deployment `Profile::INITIAL` and the same profile
with no step budget. Full record:
[results file](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-07T13-30Z-graph-query-fanout-cliff2.md).

The engine scans every assertion once per partial row, so a point
lookup costs N steps, two hops 9N and a three-step path 7N, whatever
the result size. Each step costs about 30 to 80 ns on a CI-class
runner: 3.3 ms p50 for a point lookup at 10⁵ assertions, 70 ms for two
hops. The cliff is the deployment step budget of 10⁶. At 10⁶
assertions every two-hop and path query is refused (40 of 40 each), and
a point lookup uses the whole budget at 63 ms p50. The brute-force
oracle matched at 10⁴. Standing subscriptions have no surface on `main`
and are not measured.

Term indexes moved the cliff (same day,
[results file](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-07T16-20Z-graph-query-fanout-indexed.md)).
A snapshot now indexes subject, predicate and object by graph, and each
pattern reads the shortest candidate list its known terms name. A point
lookup takes 8 steps at every size (4 µs p50 at 10⁶), two hops 72 and
the path 56, and nothing is refused at 10⁶. A page now also stops
once it holds its rows plus one, so the first page of a hot object's
backlinks takes 101 steps at every size (15 µs p50 at 10⁶, down from
20,422 steps and 19 ms). A deep page still costs its offset, since a
resume re-evaluates the rows before it.

## Many-worlds command latency by world count (cliff 6, measured 2026-12-03)

The `many_worlds` workload (#18847) was swept by active world
count on a 4-vCPU CI-class dispatch runner (release bench
profile). Full record:
[results file](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-03T18-50Z-many-worlds-cliff6-sweep.md).

The cliff is sharp, not gradual. Up to 270 active worlds the
p99 command latency stays near 2.5 ms; between 270 and 280
throughput collapses to tens of acknowledged inputs per second
and most inputs miss the run window. Three controls separate the
cause: the collapse follows world count rather than offered load
(300 worlds at a lower event rate still collapses, 200 worlds at
a higher rate does not), it appears in sync, batched and async
journal ack modes alike, and it sits well above the 256-world
open limit, so admission is not the wall. The cause was
contention on the shared guest burn budget: every waiter parked
on one condition variable woken with `notify_all` and re-ran a
linear grant scan under the lock, while holding a runtime thread
through `block_in_place`. Waking only the entitled waiter
(#19336) removed the cliff: 300 and 400 active worlds now finish
on time with p99 near 2.4–2.6 ms
([re-run](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-03T19-16Z-many-worlds-cliff6-after-burn-wake.md)).
At 1,000 active worlds the run completed but sustained only about
820 inputs/s. That second cliff (#19350) was load-driven: the
burn budget still ran its grant scan over every queued call under
its lock, so each grant slowed as the queue grew. Keeping the
queue in grant order (#19452) holds throughput at about 6,700 to
7,000 inputs/s from 400 to 1,000 active worlds, where it had
fallen to 800 to 1,600
([results](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-04T00-35Z-many-worlds-second-cliff-sorted-burn-queue.md)).
These numbers establish the curve's shape on this host class, not
a product limit.

## What can move on the scale chain

| Issue                                                                                                                            | Current evidence                                                                                                                                                                                                                                                      | Smallest next action                                                                                                                                                                                                                             |
| -------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| [#6304](https://github.com/developing-today/code/issues/6304)                                                                    | Open parent; native blocking relation names [#6281](https://github.com/developing-today/code/issues/6281). The stress-program design, breakdown and first table exist. Review status and the completeness of its first findings separately from the nominal relation. | Update the priority ledger with measured frame/memory rows, requested versus achieved participant counts, and the later approved join result.                                                                                                    |
| [#13083](https://github.com/developing-today/code/issues/13083)                                                                  | Seeded generator issue closed Nov 23 at 09:45 UTC; it records workload limits in the manifest.                                                                                                                                                                        | Reference its manifest and expected state hashes. No new generator is needed.                                                                                                                                                                    |
| [#13085](https://github.com/developing-today/code/issues/13085), [#13086](https://github.com/developing-today/code/issues/13086) | Frame and memory issues closed 11:19 and 11:47 UTC. The [#13087 dependency comment](https://github.com/developing-today/code/issues/13087#issuecomment-7098060142) predates both closures.                                                                            | Replace those two obsolete “in flight” edges in the ledger. Retain the separate join and participant-limit annotations.                                                                                                                          |
| [#13084](https://github.com/developing-today/code/issues/13084)                                                                  | The [morning approval hold](https://github.com/developing-today/code/issues/13084#issuecomment-7097341046) was released before the issue closed with [join benchmark PR #13424](https://github.com/developing-today/code/pull/13424).                                 | Use the linked result and its reported input tiers, machine, checkpoint and state-hash oracle when reconciling downstream claims.                                                                                                                |
| [#13087](https://github.com/developing-today/code/issues/13087)                                                                  | Open. Lane RE stood down on prerequisites; the named prerequisite #13084 has since closed through [join benchmark PR #13424](https://github.com/developing-today/code/pull/13424). The target calls for five repetitions.                                             | Publish the existing per-axis evidence and resolved join prerequisite in the book. Preserve an explicit 320 requested/256 attained row until a separate measured policy supports more. No 10× run is required for this documentation correction. |
| [#13088](https://github.com/developing-today/code/issues/13088)                                                                  | Open. Its named prerequisites are the full 10× run and group-commit [#8239](https://github.com/developing-today/code/issues/8239); the latter closed November 17.                                                                                                     | Keep #13087 first. Preserve “unmeasured” for 100× memory, join and whole-workload wall. Document the server-class manifest requirement; start no 100× run in this pass.                                                                          |

**Participant policy recommendation.** Keep 256 as the default, retain the program’s 320/3,200 stress targets, and store requested and attained counts side by side. The [world limits](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/pkgs/id/crates/id-worlds/src/world/mod.rs#L155) call this the maximum number of active capabilities. The [generator](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/pkgs/id/benches/world_bench.rs#L2209) applies `min(target, default)` and emits the wall. A separately named opt-in profile would allow a future cap experiment without altering admission for every installation. Raising the product default would require acceptance evidence for issuance, restore, checkpoint limits, revocation, memory, broadcast fan-out and tail latency at the new population. Reducing the published tier targets would change the question being measured. A capped configuration can give useful full-tier results on the other axes as long as each row records the actual population.

## Web assets and the AI file-management dependency

The architecture decision is settled: [#6377 closed with compile-time embedding](https://github.com/developing-today/code/issues/6377#issuecomment-7127117222). The web build stays separate, and the CLI embeds the resulting `web/dist` through the [asset handler](https://github.com/developing-today/code/blob/2b3f6beed7b2bdb053fbc76b2970a958f8e0eb79/pkgs/id/crates/id-web/src/assets.rs). [#12874](https://github.com/developing-today/code/pull/12874) made changes to that directory trigger recompilation. This keeps single-binary distribution; runtime asset lookup was not implemented and is not required by the recorded decision.

[#6381](https://github.com/developing-today/code/issues/6381) is still parked, but not on web asset packaging. [The local-only provider decision](https://github.com/developing-today/code/pull/20155) and [one-file tag-suggestion implementation](https://github.com/developing-today/code/issues/20152) are already landed. The [remaining gate](https://github.com/developing-today/code/issues/6381#issuecomment-7752882867) is a scoped natural-language search or metadata-extraction slice under that local-only contract. Atlas-derived views are tracked separately in [#22306](https://github.com/developing-today/code/issues/22306) and [#23184](https://github.com/developing-today/code/issues/23184); neither the embedding decision nor the tag-suggestion feature proves these views are wired.

## Discovery depends on more than its schema

[The v1 design](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/doc/2026-11-16_design_id6287_discovery_registry_federation_v1.md) defines ordered discovery, authenticated announcements, maximum seven-day lifetime, and republishing at half the effective lifetime. The signed list is a curator’s inclusion decision; the included announcement retains its own world signature. A registry entry does not confer a world join capability. [The publisher schema](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/pkgs/id/crates/id-sync/src/announcement.rs) and [the registry list](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/pkgs/id/crates/id-sync/src/registry.rs) are present at the inspected commit.

| Issue                                                                                                                             | Verified state and dependency                                                                                                                             | Smallest next action and oracle                                                                                                                                                                                                            |
| --------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| [#10705](https://github.com/developing-today/code/issues/10705) / [#10707](https://github.com/developing-today/code/issues/10707) | Both closed, covering announcement schema/signing and registry list/publisher/mirroring.                                                                  | Treat them as available inputs. Preserve both signatures through import.                                                                                                                                                                   |
| [#10706](https://github.com/developing-today/code/issues/10706)                                                                   | Open, blocked and assigned. Its body names #10705 as predecessor, which has closed. Current queue/claim cause needs a fresh owner read.                   | Assigned route should reconcile the blocker and test an operator-signed record, fake-clock half-life republish, then publisher shutdown/expiry against a controlled pkarr receiver. The world key stays on the publishing node.            |
| [#10708](https://github.com/developing-today/code/issues/10708)                                                                   | Open, blocked and assigned. Schema and registry records exist; #10706 stays open.                                                                         | Resolver fixture: a stale registry entry and fresher valid pkarr record must yield the fresher sequence, with expired entries excluded. Cover invite-only and unlisted worlds and the policy for directly conflicting signed observations. |
| [#10709](https://github.com/developing-today/code/issues/10709)                                                                   | Open. Its body depends on the resolver.                                                                                                                   | Once ready, verify private-world visibility, empty subscriptions on a fresh self-host and that relay-required mode opens no direct connection.                                                                                             |
| [#10712](https://github.com/developing-today/code/issues/10712)                                                                   | Open, blocked and assigned. Its entry condition names the registry-list publisher and client subscription setting. The first closed; #10709 remains open. | The existing route can document query cases now, including local unions and independently signed delistings; defer the gated endpoint design phase until client-setting evidence exists.                                                   |

## Jurisdiction-bound hosting and migration

The following are engineering properties for the existing design and tests. Actual provider availability is an operational input to the program. No production jurisdiction was certified or probed in this pass. The [provisioning guard](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/pkgs/id/hosted-worker/src/provisioning.ts) consumes account evidence and checks configured namespace and bucket restrictions before enablement. [The authoritative design](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/doc/2026-11-01_jurisdiction_aware_user_store_design.md) and [the world-specific design](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/doc/2026-11-01_design_id3397.md) establish the user/world separation.

| Route                                                                                                                                         | Current state and smallest safe continuation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| --------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| [#3399](https://github.com/developing-today/code/issues/3399) authoritative directory                                                         | [#13223](https://github.com/developing-today/code/pull/13223) merged Nov 23 at 11:22 UTC. The [new constructor](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/pkgs/id/hosted-worker/src/account-directory.ts) validates explicit jurisdiction, starts in stable phase and leaves migration fields unset. Persistence and unique-subject transactions lie outside that change. The issue is assigned. Its existing route can prove concurrent duplicate signup returns the same immutable row, conflicting choices preserve the original, and invalid input leaves no account record/object. |
| [#3400](https://github.com/developing-today/code/issues/3400) restricted entry routing                                                        | Open with assigned/blocked queue markers. Existing [routing.ts](https://github.com/developing-today/code/blob/4cfceaa8afc08cf2cea88b9d733a2ace14c8ad5a/pkgs/id/hosted-worker/src/routing.ts) fails closed without validated scope. Follow the guard across every identity-bearing entry, including alarms/bridges. A synthetic missing/mismatched binding must derive no destination object and cause no writes.                                                                                                                                                                                                                     |
| [#3403](https://github.com/developing-today/code/issues/3403) provisionability                                                                | In review. Link the existing guard and accepted evidence profile. Unknown/unavailable DO support, absent/mismatched bucket or unrestricted fallback leaves a jurisdiction disabled. Deployed evidence [#2285](https://github.com/developing-today/code/issues/2285) is an independent dependency for enabling real service.                                                                                                                                                                                                                                                                                                          |
| [#3401](https://github.com/developing-today/code/issues/3401) user blobs and directory minimization                                           | Blocked and assigned; depends on hosted routing and #2285. Compare the same content bytes in two synthetic partitions. Reference visibility and local reachability use only the selected partition, and a missing binding cannot read through to another.                                                                                                                                                                                                                                                                                                                                                                            |
| [#3404](https://github.com/developing-today/code/issues/3404) fenced migration                                                                | Open [PR #13167](https://github.com/developing-today/code/pull/13167) already implements a proposed pure phase machine and explicitly leaves persistence, production orchestration and runtime fencing outside the slice. Leave its ownership intact. Review oracle: stale epoch/fence requests fail, a source-freeze acknowledgement precedes CAS switch, the target serves only after switch, and post-switch recovery moves forward.                                                                                                                                                                                              |
| [#3402](https://github.com/developing-today/code/issues/3402) resumable transfer                                                              | Depends on the fenced control plane. Use signed synthetic fixtures to compare export/import manifests at interrupted and completed copies. Shared source references survive cleanup policy. No live migration or deletion is part of this review.                                                                                                                                                                                                                                                                                                                                                                                    |
| [#5528](https://github.com/developing-today/code/issues/5528) and [#9935](https://github.com/developing-today/code/issues/9935) world storage | #5528 tracks world-specific deliverables. #9935 already owns partition-local world references, deduplication and safe GC and is blocked. Attach world-specific assertions to that issue after #3401. Before deletion in a fixture, prove there are no remaining authorized world references or retention pins in that partition under concurrent changes.                                                                                                                                                                                                                                                                            |

Issue labels and recorded PR activity demonstrate existing routes, but a complete read of the latest comments on every discovery/jurisdiction child was unavailable under the unauthenticated REST core quota. Those rows therefore make no assertion that an assigned worker is idle or that a blocked issue may be reclaimed. Fresh issue/claim reads remain required before a repository change.

## Canonical living specifications and CI

- **Capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (97-entry `PRODUCTION_CATALOG_ENTRIES` — 84 runtime providers + 13 `PlatformModule`s — and 2 `CLIENT_CATALOG_ENTRIES`, 7 `CapErrorCode` wire codes, and typed `CapError::*` constructors).
- **Host ABIs & platforms:** Plaza Host ABI v1 in [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired `plaza_compiler_dialect_version() -> 1` and `plaza_state_codec_version() -> 1`), Web Wasm ABI v1 in [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and native 3-callback stdio in [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc).
- **Shell contract:** [`shell-contract.v1.json`](../../contract/shell-contract.v1.json) (version 1, revision 30; 4 transports: `iroh`, `websocket`, `ssh-exec`, `https`).
- **Schedules & CI workflows:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md), [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` / `08:41 UTC` plus `workflow_dispatch`, `5`–`60` minute per-job timeouts), [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` / `07:17 UTC` plus `workflow_dispatch`), and [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
