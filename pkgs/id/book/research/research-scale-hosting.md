# Scale, hosting shapes, and the long horizon

_Track H of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-03 against `main` at `f85a41c42d`. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). This chapter builds on the two existing scale chapters — [`scale.md`](scale.md) (measurements and dependency chains) and [`research-measurement.md`](research-measurement.md) (what the measurements establish, and pilot design discipline) — and on [`research-operations.md`](research-operations.md) (intermittent peers and hosted backstops). It does not re-derive their numbers; it names the cliffs, attaches a load-test plan to each, and states what the platform owes each hosting shape. Nothing here was built or run; measured values are quoted from those chapters with their conditions. Where a statement is an inference rather than a reading, it says so._

## The answer first

ID's measured position is better than its unmeasured position is wide:

- **Measured**: a single process holds 11,001 worlds at 10× tier for roughly 18–22 KB of baseline-relative RSS per idle world; a hot world of 100,000 events and 256 members costs about 20 MB incremental; rendering a fixed view is history-length-independent (≈130–150 µs at 10k, 100k and 1M applied inputs). The known misses are also measured: many-worlds command p99 of 4,549 ms against a 50 ms target, and a fuel-spin isolation ratio near 3.8–3.9 against 1.10.
- **Unmeasured**: everything the prompt's scale targets actually promise — hundreds of users routinely in _one_ world, thousands at peak, terabytes of graph + blob data, serious bandwidth. No cliff on that path has a completed load test: graph query fan-out, journal validation at terabyte history, blob replication, and namespace resolution at scale are all unmeasured, and the participant cap (256 active capabilities per world, with the 320/3,200 stress targets recorded as requested-vs-attained) is a policy wall that has never been re-measured since it was set.

So Track H's deliverable is not a verdict but a map: six cliffs, each with the smallest load test that would discriminate "fine" from "wall", a cost ceiling, and an oracle — in the pilot style `research-measurement.md` established. And a hosting contract: four shapes, one world package, and the specific things the platform owes each shape so a world can move between them without being rewritten.

## The cliffs, and the test that finds each one

> **Status update (2026-12-31, `main` at `8e0c3a05`):** Two underlying mechanisms referenced as unlanded proposals in Cliffs 4 and 5 below now have landed Rust implementations on `main`: (1) Track A's Jini-style distributed leasing and namespace renewal (`IDEA-0476`, `IDEA-0542`) in [`pkgs/id/crates/id-core/src/jini_lease/mod.rs`](../../crates/id-core/src/jini_lease/mod.rs), [`pkgs/id/crates/id-caps/src/lease_policy/mod.rs`](../../crates/id-caps/src/lease_policy/mod.rs), and [`pkgs/id/crates/id-store/src/namespace_registry.rs`](../../crates/id-store/src/namespace_registry.rs); and (2) Track I's `IDBUNDLE/2` whole-node backup and optional `BagIt` v1.0 companion emitter/verifier (`IDEA-0647`) in [`pkgs/id/crates/id-core/src/idbundle_v2.rs`](../../crates/id-core/src/idbundle_v2.rs), [`pkgs/id/crates/id-store/src/node_backup/mod.rs`](../../crates/id-store/src/node_backup/mod.rs), and [`pkgs/id/crates/id-cli/src/cli/backup.rs`](../../crates/id-cli/src/cli/backup.rs). The large-scale load-test plans and measurements for Cliffs 1–6 remain follow-up work.

### Cliff 1 — Participant admission and broadcast fan-out in one hot world

The default maximum of 256 active participant capabilities is the hardest wall in the system today, and it is a _policy_ wall: the generator records requested vs attained (320 requested, 256 attained at 10×), and hub-ceiling trackers (#15056, 256 open worlds; #16266, 1,024 sessions) mark the neighbouring caps. What is unknown is the cost curve behind the wall: fan-out of one input to N members, journal append under N concurrent actors, and tail latency as N grows. **Load-test plan**: extend the existing world_bench hot-world profile at 64 / 128 / 256 members with a sustained-input workload (not just admission), reporting per-input fan-out time distribution and journal append throughput on the batched path; ceiling: the existing 10× harness budget on the reference laptop class; oracle: state hash equality across members plus the recorded requested/attained pair. Only after that curve exists does a 257+ experiment (per research-measurement.md's boundary pilot) mean anything.

### Cliff 2 — Graph query fan-out

Apps read the graph through queries whose cost grows with the reachable subgraph, and Track C's live queries add standing subscriptions on top. Nothing measures query latency against graph size, fan-out degree, or subscription count; a popular object (a busy world's directory entry) is a hot spot by construction. **Load-test plan**: a generated graph at 10⁵ / 10⁶ / 10⁷ objects with a realistic degree distribution, three query shapes (point, neighbourhood-2, path), with and without 100 standing subscriptions on the hot object; report p50/p99 and the subscription delivery lag; oracle: result-set digest equality against a brute-force scan at the smallest size. This is the cliff most likely to be hit first by Track F's live-query apps, so it gates IDEA-0486.

### Cliff 3 — Journal validation and replay at long history

Track G established that a world regenerates from module hash + seed + journal. The measured compaction high-water marks (5.59 MiB at 2,000 entries; 89.34 MiB at 100,000) come with the caveat that fixture construction shared the process, so phase attribution is unresolved — and no measurement exists at 10⁷ entries, the size a busy world reaches in a year of heavy use (the design assumption in #18437: hundreds to thousands of concurrent users, terabytes of data). **Load-test plan**: research-measurement.md's phase-isolation pilot (separate fixture process; workers stopping after open / after restore / after replacement) extended to 10⁶ and 10⁷ entries, plus a checkpoint-position sweep so restore time is reported as a function of distance from the last checkpoint; oracle: recovered entry count and journal head digest. The output decides the checkpoint cadence policy, which today is a constant, not a measured choice.

### Cliff 4 — Blob replication and terabyte data

Blobs are graph objects whose metadata carries an external content hash (Track B's design space); the graph can reach terabytes while any one host holds a fraction. Unmeasured: replication convergence time for a large blob set across intermittently connected peers, garbage-collection safety (an unreferenced blob on host A may be the only copy of a referenced-on-B blob whose reference has not yet replicated), and restore time for a whole world export (Track I's backup surface). **Load-test plan**: two hosts plus the hosted backstop, a 10 GB synthetic blob set with a known reference graph, one host offline for half the run; measure time-to-convergence after reconnect and verify zero referenced blobs collected during a GC pass run mid-partition; oracle: content-hash inventory equality on both hosts. GC safety under partition is the property to prove, not throughput.

### Cliff 5 — Namespace resolution

"Enter the chess world" resolves a human name through upstreams and opinions (Track B) — a lookup that sits in front of every join. Unmeasured: resolution latency as the namespace grows and as opinion chains lengthen, and behaviour when upstreams disagree or are unreachable. Track A's leasing proposal (IDEA-0476) adds renewal traffic proportional to registrations. **Load-test plan**: a synthetic namespace of 10⁵ entries with three upstream layers, resolution p99 online and with the top upstream down; oracle: the resolved world ID matches the fixture's declared winner under the stated precedence rule. This test is cheap and should run before the namespace design hardens, not after.

### Cliff 6 — Many-worlds command latency (the known miss)

The 4,549 ms p99 against a 50 ms target is the one cliff already found, and it is a _scheduling_ cliff: many worlds sharing one process, where one world's work delays another's commands (the fuel-spin isolation ratio tells the same story). **Load-test plan**: research-measurement.md's contention pilot (isolated vs competing workload pairs) repeated across world counts 100 / 1,000 / 10,000 to find the count at which p99 crosses target; oracle: the deterministic control world's state hash. Until this is run, "holds 11,001 worlds" and "serves 11,001 worlds" remain different claims, and only the first is evidenced.

## Hosting shapes: one world, four homes

The same world package must run in every shape; what changes is who operates the host, what the backstop is, and which platform obligations matter most.

| Shape                                                                                                                   | Who runs it            | The platform owes it                                                                                                                                                                                                                                                                                                     |
| ----------------------------------------------------------------------------------------------------------------------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Solo server** — a simple server on a user's own machine                                                               | the world's owner      | Zero-config start; the world directory and journal on local disk; restore drills (#13744) runnable by the owner; an export that is complete without any network (graph + blobs + journal)                                                                                                                                |
| **Friend by ticket** — a friend connects by iroh ticket to a home-hosted world                                          | the owner, plus guests | Join by capability-bearing ticket with the pre-join facts of IDEA-0479; presence and chat as platform services (IDEA-0482); honest behaviour when the host sleeps — the world is unavailable, and clients must say so rather than show stale state as live                                                               |
| **Community hub** — a hub hosts many worlds for a community                                                             | a community operator   | Per-world isolation evidence (Cliff 6), quotas as capabilities (Track I), operator-as-participant tooling (IDEA-0478), host succession (IDEA-0483) so the community can move hubs                                                                                                                                        |
| **Hosted backstop / central** — the Cloudflare Worker + per-tenant Durable Object plane, up to a big central deployment | the platform operator  | The custody vocabulary of research-operations.md (saved / pending / accepted / retained-until) surfaced to apps verbatim; per-tenant D1 state and blob references (#15538's landed slices) as the persistence floor; a world must be able to _leave_ — export to a solo server is a shape change, not a rescue operation |

The invariant across shapes: a world's identity, journal and capability rules do not change when its hosting does. A shape change is an operations event (export, move, restore, re-announce), never an app change. Any feature that only works in one shape is a platform bug by this contract — the historical evidence is Track A's: PLATO communities died with their host, and Furcadia survived by staying small enough to move.

## Pilot budgets for quiet hosting costs

These are **proposed acceptance ceilings for a synthetic pilot**, not measured capacity, production limits, retention defaults, or provider guarantees. The idle RSS figures above tell us nothing about persisted directory bytes, backup duration, or GC scan time.

| Shape            | Pilot world count per host or bounded batch |                 Directory metadata | Incremental backup window | Incremental GC scan window |
| ---------------- | ------------------------------------------: | ---------------------------------: | ------------------------: | -------------------------: |
| Solo server      |                                  1, 10, 100 |  4 KiB per world + 64 KiB per host |                     5 min |                       30 s |
| Friend by ticket |                                  1, 10, 100 |  4 KiB per world + 64 KiB per host |        10 min while awake |           30 s while awake |
| Community hub    |                          100, 1,000, 10,000 |   4 KiB per world + 1 MiB per host |                    30 min |                      5 min |
| Hosted backstop  |                          100, 1,000, 10,000 | 4 KiB per world + 1 MiB per tenant |   15 min per tenant batch |     2 min per tenant batch |

- **Directory.** Count encoded directory records and directory-specific indexes, including fixed host or tenant overhead; exclude journals, blobs and world payloads. Compare the byte ceiling at each tier against inactive retained worlds too, not just active sessions. At 10,000 worlds the proposed 4 KiB slope contributes about 39.1 MiB before fixed overhead.
- **Backup.** At each tier, begin with one verified baseline; then run a no-change interval and a fixture that modifies 1% of worlds (at least one), each adding 64 KiB of journal and 1 MiB of blob data. Time from inventory start through verified manifest; report scanned, read, uploaded and deduplicated bytes separately. Reopen one changed and one unchanged world from the backup, where both exist. Report full-baseline and restore times separately; neither is covered by the incremental ceiling. An asleep owner-host must report the missed window, not a successful zero-byte backup.
- **GC.** Use workloads with 1% newly eligible candidates and with no new candidates. Time a complete logical incremental scan, including resumed pages, not one conveniently fast page. Record candidates, deferred candidates, and reads/writes; use mark-only fixtures until the partition oracle in Cliff 4 and restore retention pass. Exceeding a time or scan budget pauses cleanup rather than skipping reachability.
- **Review.** At every aggregation pass record exact revision, fixture seed, requested and actual world counts, hardware or runner, cold/warm cache, and pass/miss/not measured for each cell. Use the same fixture and placement between revisions. Split work into resumable pages when a window is missed; keep the miss visible until rerun. Do not extrapolate a 10,000-world run to a million worlds or change live scheduling based on this table alone.

## The long horizon

- **Data outlives code.** Journals and graph data written in year one must be readable in year five; that makes format versioning (Track I) a scale property, not a hygiene one: the migration path is exercised at terabyte scale or it is not exercised at all.
- **Costs compound quietly.** Idle worlds are cheap per unit (≈20 KB) and numerous by design; the long-horizon risk is not one big world but a million small ones — directory size, backup windows, and GC passes are the costs that grow while nobody watches. Each needs a stated budget in the hub shape.
- **The reflection loop is the maintenance mechanism.** Track H's third commission is procedural: at every aggregation pass, a short "what a routine user would expect next" memo, folded into the priority order. This chapter's reflection (below) is the first instance written as a track deliverable; the practice, not the memo, is the deliverable. The standing Phase 4 pass-by-pass reflection log lives in [Routine-user reflection memo: 3 months, 1 year, 2 years, and 5 years](research-reflection-memo.md).

## Reflection: what a routine user would want next

- **After 3 months**: their world to open as fast as it did on day one, whatever its journal has grown to — restore time is a user feature.
- **After 1 year**: to move a world from their laptop to a hub (or back) as an afternoon's errand, with members noticing only the address change.
- **After 2 years**: capacity honesty — the platform tells them before a world hits a cap (members, storage, fan-out), with the measured number, not after a refusal.
- **After 5 years**: terabytes of their community's history still queryable, still exportable, and still theirs — on hardware and hosting that did not exist when the data was written.

## Ideas for the inventory

Appended to [`idea-inventory.toml`](idea-inventory.toml) as IDEA-0516 to IDEA-0523. (Renumbered twice at merge time — originally 0492–0499, then 0500–0507: Track B (PR #18824) landed first at 0492–0499 and Track C (PR #18829) at 0500–0505, with 0508–0515 held by an in-flight sibling PR; merged and held assignments stand, so this chapter takes 0516–0523.)

| ID        | Idea                                                                                                                                                                                        |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| IDEA-0516 | Run the six cliff load tests as one programme, in the pilot style of research-measurement.md: smallest discriminating comparison, cost ceiling, digest oracle, requested/attained recorded. |
| IDEA-0517 | Measure the hot-world fan-out curve (64/128/256 members, sustained input) before any experiment that raises the 256 participant cap.                                                        |
| IDEA-0518 | Set checkpoint cadence from the journal-replay measurements (restore time vs distance from checkpoint at 10⁶–10⁷ entries), not as a constant.                                               |
| IDEA-0519 | Prove blob GC safety under partition before throughput: no referenced blob collected while its reference may not have replicated.                                                           |
| IDEA-0520 | Publish the hosting-shape contract: one world package, four shapes, shape change as an operations event; a feature that works in only one shape is a platform bug.                          |
| IDEA-0521 | Capacity honesty: hosts report distance-to-cap (members, storage, fan-out) from measured curves, surfaced to operators before refusals happen.                                              |
| IDEA-0522 | Budget the quiet costs of many small worlds — directory size, backup windows, GC passes — with a stated per-shape budget reviewed at each aggregation pass.                                 |
| IDEA-0523 | Institutionalise the reflection loop: one "what a routine user would expect next" memo per aggregation pass, folded into the priority order.                                                |

## Candidate issues

Checked against open issues on 2026-12-03: the scale spine (#6281 → #6304 → #6305 → #6306 → #6307), #13088 (100× feasibility, gated on #6304's 10× record) and the hub-ceiling trackers #15056/#16266 already own the run programme; nothing open covers the hosting-shape contract or capacity honesty as named work. Recorded for Phase 2 filing under the track protocol; this lane files none directly.

1. **The cliff-test programme** (IDEA-0516 to IDEA-0519): attach the four unmeasured cliff tests (query fan-out, journal replay at 10⁷, blob GC under partition, namespace resolution) to the #6304 spine as named sub-work, so the 100× question in #13088 inherits their evidence.
2. **The hosting-shape contract** (IDEA-0520, IDEA-0521): one design issue stating the four shapes, the per-shape platform obligations, and the capacity-honesty surface.

## Offline capacity preview and live reporting

[The operator capacity issue #23054](https://github.com/developing-today/code/issues/23054) now tracks IDEA-0521. The four-shape contract and the offline forecast do not by themselves establish live operator reporting.

The offline capacity preview (`pkgs/id/crates/id-worlds/examples/capacity_preview.rs`) reads one regular JSON file, up to 256 KiB. Give it an explicit report time (`now_secs`) and one to three distinct curves named `members`, `storage_bytes` or `fan_out`. Each curve supplies its cap and timestamped measurements; an empty sample list represents an unmeasured dimension. Duplicate dimensions are rejected. The report labels observations as caller-supplied and distinguishes measured, stale and missing evidence rather than treating missing observations as spare capacity.

[The preview verification](https://github.com/developing-today/code/pull/28121) used local input fixtures; [the later arithmetic verification](https://github.com/developing-today/code/pull/32266) covered a rising rate whose intermediate scaling would otherwise overflow. These are offline checks, not evidence of collection, live operator alerts or a demonstrated hosting limit. Wiring per-host observations into a live report and verifying that operators see measured headroom before refusals remains open under #23054.

## Host ABI & Platform Contract

Across all four hosting shapes evaluated in this note, Roc guest worlds, browser apps, and native CLI tools execute against three living host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for guest capability `wants` declarations, ceilings, and provider contracts enforced by the world runtime.
- **Host ABI:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary between compiled world modules and the `id-worlds` host.
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
