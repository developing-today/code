# Deterministic network and storage simulator example

This dependency-free example (`#22018`) simulates delivery timing, directed loss
windows, receiver-local clock offsets, and atomic journal recovery in memory. It
neither runs a live ID peer nor opens sockets or writes a real journal. The
script compiles `lib.rs` with `rustc --edition=2024 --test` into a temporary
directory (`mktemp -d`) and removes it on exit even when a test fails.

Run via Fleet against a pushed ref, not on the laptop or sandbox:

```sh
fleet queue dispatch --repo developing-today/code --ref "$ref" \
  --command 'nix develop ./pkgs/id --command bash pkgs/id/examples/id-netsim/verify.sh' \
  --dispatch --json
```

Omit the argument to run all 43 tests across the 5 test modules (`tests`: 25,
`clock::tests`: 6, `journal::tests`: 6, `ticket_compaction`: 2,
`placement_trial`: 4). To reproduce one failure, append its fully qualified
`module::test_name` (validated against `^[[:alpha:]_][[:alnum:]_]*(::[[:alpha:]_][[:alnum:]_]*)+$`):

```text
nix develop ./pkgs/id --command bash pkgs/id/examples/id-netsim/verify.sh tests::partition_is_directional_and_heals_at_its_end
```

Invalid argument counts, malformed filter syntax, or a misspelled test name exit
with status `2` (never a successful empty run). This verifies the synthetic
example only; it is not evidence of live-peer or cross-platform conformance.

## Core simulator modules and bounds

- **`lib.rs` (`Plan`, `Direction`, `Outcome`, `Observation`, `PlanError`)**:
  Models integer-tick delivery with per-direction partitions (`partition`,
  `remove_partition`), per-link timing overrides (`set_link_timing`,
  `clear_link_timing`), duplicate delivery (`send_with_duplicate`), in-memory
  branching (`fork`), and range observation (`trace_through`, `trace_between`,
  `observe_between`, `observe_direction_between`, `trace`). Hard bounds: `MAX_EVENTS = 4096`,
  `MAX_PARTITIONS = 128`, `MAX_LINK_TIMINGS = 128`, and `MAX_JITTER = 65_535`.
  Overflow or invalid inputs return `PlanError` without mutating state.
- **`clock.rs` (`PeerClocks`, `ReceiverReading`, `ClockError`)**: Projects
  receiver-local tick readings (`set_offset`, `schedule_offset`, `cancel_offset`,
  `local_tick`, `project`) without feeding back into global delivery order or
  loss windows. Hard bounds: `MAX_OFFSET_PEERS = 128`, `MAX_OFFSET_CHANGES = 256`.
- **`journal.rs` (`VirtualJournal`, `JournalError`)**: Models single-record and
  batch staging/commit (`stage`, `commit`, `stage_batch`, `commit_batch`), crash
  and torn-prefix simulation (`crash`, `crash_during_single_append`), and reopen
  (`reopen`, `reopen_with_repair`, `committed`). Hard bounds:
  `MAX_RECORD_BYTES = 4096`, `MAX_RECORDS = 128`.

## Synthetic read-your-writes ticket accounting (`ticket_compaction.rs`, #27412)

The fixture compares a vector carrying each acknowledged position with the
maximum per shard **and verified history** across 4 streams (`(0, 7)` through
`(3, 7)`). Its fixed-width toy encoding writes a 4-byte big-endian count prefix
plus 16 bytes per entry (4-byte shard, 4-byte history, 8-byte position): `516`
bytes for 32 positions (`4 + 16 × 32`) and `68` bytes for four maxima
(`4 + 16 × 4`). Across 16 deterministic replica snapshots at lags of `0, 1, 2,
4, and 8` positions, the respective miss counts are `0, 4, 5, 7, and 11` in both
forms. This comparison assumes contiguous verified history. A higher position in
another history is not a match.

These counts measure only this fixture, not a signed wire encoding, cache hit
rate in production, real network latency, or a released replica behavior.

## Synthetic placement trial (`placement_trial.rs`, #27644)

A single `4 KiB` (`OBJECT_BYTES = 4096`) object stays fixed or follows demand
across `REGIONS = 4` (`ALLOWED = [true, true, false, true]`,
`ROOM = [true, true, true, false]`) after one or two consecutive qualifying
windows (`MIN_GAIN = 4` above the current location, breaking ties by lowest
region index). Requests count against the placement at the start of each window;
a proposed move only affects later requests. On five windows of 20 requests to a
new eligible region the two-window planner serves `60` locally, compared with
zero for fixed placement, at one proposed `4 KiB` move. On six alternating
windows the one-window rule proposes `6` moves and `5` reversals (`0` local
requests, `24 KiB` proposed); fixed and two-window placement each serve `60`
requests locally and propose no moves. The fixture also checks that budget,
residency eligibility, and available space constrain proposals independently.

A return-to-origin trace exposes a budget tradeoff. Five windows in each
region yield `100` local requests with fixed placement. A budget one byte short
of two moves (`2 * 4096 - 1`) allows the outward move but not the return,
dropping locality to `60`. With both moves allowed, `120` requests are local at
a proposed cost of `8 KiB`. This policy can lose to the fixed baseline even
though its first decision passes the sustained-demand rule.

These are deterministic request counts for toy traces, not observed
latency, production cost, a shipped planner, or authorization to move data.

For a directed link drill, use `Plan::observe_direction_between` to inspect only that direction in an inclusive arrival window without consuming the plan. Observations retain their global insertion sequence and arrival-time partition outcome.

## Public modules, errors, and bounds

Verified against `lib.rs`, `clock.rs`, `journal.rs`, and `verify.sh`:

- **Root (`lib.rs`)**: `Direction { from: u16, to: u16 }`,
  `Outcome::{Delivered, Partitioned}`, `Observation { arrival, sequence,
direction, message_id, outcome }`, and `Plan` (`new`, `fork`,
  `partition`, `remove_partition`, `set_link_timing`, `clear_link_timing`,
  `remaining_event_slots`, `send`, `send_with_duplicate`, `trace_through`,
  `trace_between`, `observe_between`, `observe_direction_between`, `trace`).
  - `PlanError`: `InvalidPartition`, `TooManyPartitions`, `TooManyEvents`,
    `JitterTooLarge`, `InvalidLink`, `TooManyLinkTimings`,
    `DeadlineOverflow`, `InvalidTraceWindow`.
  - Hard bounds: `MAX_EVENTS = 4096`, `MAX_PARTITIONS = 128`,
    `MAX_LINK_TIMINGS = 128`, `MAX_JITTER = 65_535`.
- **Clock (`clock.rs`)**: `PeerClocks` (`set_offset`, `schedule_offset`,
  `cancel_offset`, `local_tick`, `project`), `ReceiverReading { event,
local_tick }`, and `ClockError::{TooManyPeers, TooManyChanges,
OutOfRange { peer, global_tick, offset }}`. Hard bounds:
  `MAX_OFFSET_PEERS = 128`, `MAX_OFFSET_CHANGES = 256`.
- **Journal (`journal.rs`)**: `VirtualJournal` (`stage`, `commit`,
  `stage_batch`, `commit_batch`, `crash`, `crash_during_single_append`,
  `reopen`, `reopen_with_repair`, `committed`) and
  `JournalError::{InvalidLength, Full, AlreadyStaged, NothingStaged,
Offline, WrongCommitKind}`. Hard bounds: `MAX_RECORD_BYTES = 4096`,
  `MAX_RECORDS = 128`.
- **Harness (`verify.sh`)**: compiles `lib.rs` with
  `rustc --edition=2024 --test`, accepts at most one `module::test_name`
  filter, and exits `2` on invalid filter syntax or an unmatched test name.

## Host ABI & Capability Boundary

- **Standalone synthetic Rust example:** Compiled directly via `rustc --edition=2024 --test` from [`lib.rs`](./lib.rs) with no `app.toml` manifest, no Cargo workspace dependencies, and no live network or filesystem I/O.
- **Host ABI boundary:** Runtime Roc host entrypoints and ABI contracts live in [`pkgs/id/examples/roc-world/ABI.md`](../roc-world/ABI.md) and do not apply to this pure-Rust simulator.
- **Capability & wants protocol:** Runtime capability negotiation (`wants`) is defined in [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) for live `id` hosts; this example declares no runtime capabilities.

## Fleet Schedule & CI References

Automated verification and fleet dispatch schedules for `pkgs/id` examples are tracked in the central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `08:41 UTC` (`41 8 * * *`), plus `workflow_dispatch` (per-job timeouts `5`–`60` min).
- [fleet-delivery.yml](../../../../.github/workflows/fleet-delivery.yml) — triggered on `push` to `main`, scheduled twice hourly at `:07` and `:37` UTC (`7,37 * * * *`), `workflow_call`, plus `workflow_dispatch` (per-job timeouts `5`–`60` min).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
