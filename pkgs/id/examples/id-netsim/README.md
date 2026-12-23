# Deterministic network and storage simulator example

This dependency-free example simulates delivery timing, loss windows and
journal recovery in memory. It neither runs a live ID peer nor opens sockets
or writes a real journal. The script compiles the test harness into a temporary
directory and removes it even when a test fails.

Run via Fleet against a pushed ref, not on the laptop or sandbox:

```sh
fleet queue dispatch --repo developing-today/code --ref "$ref" \
  --command 'nix develop ./pkgs/id --command bash pkgs/id/examples/id-netsim/verify.sh' \
  --dispatch --json
```

Omit the argument to run all suites. To reproduce one failure, append its
fully qualified test name to the script invocation:

```text
nix develop ./pkgs/id --command bash pkgs/id/examples/id-netsim/verify.sh tests::partition_is_directional_and_heals_at_its_end
```

A misspelled test is an error, not a successful empty run. This verifies the
synthetic example only; it is not evidence of live-peer or cross-platform
conformance.

## Synthetic read-your-writes ticket accounting (#27412)

The fixture compares a vector carrying each acknowledged position with the
maximum per shard **and verified history**. It uses a fixed-width toy encoding:
516 bytes for 32 positions and 68 bytes for four maxima. Across 16 deterministic
replica snapshots at lags of 0, 1, 2, 4, and 8 positions, the respective miss
counts are 0, 4, 5, 7, and 11 in both forms. This comparison assumes contiguous
verified history. A higher position in another history is not a match.

These counts measure only this fixture, not a signed wire encoding, cache hit
rate in production, real network latency, or a released replica behavior.

## Synthetic placement trial (#27644)

A single 4 KiB object stays fixed or follows demand after one or two
consecutive qualifying windows. Requests count against the placement at the
start of each window; a proposed move only affects later requests. On five
windows of 20 requests to a new eligible region the two-window planner
serves 60 locally, compared with zero for fixed placement, at one proposed
4 KiB move. On six alternating windows the one-window rule proposes six
moves and five reversals; fixed and two-window placement each serve 60
requests locally and propose no moves. The fixture also checks that budget,
residency eligibility, and available space constrain proposals independently.

A return-to-origin trace exposes a budget tradeoff. Five windows in each
region yield 100 local requests with fixed placement. A budget one byte short
of two moves allows the outward move but not the return, dropping locality to
60. With both moves allowed, 120 requests are local at a proposed cost of
8 KiB. This policy can lose to the fixed baseline even though its first
decision passes the sustained-demand rule.

These are deterministic request counts for toy traces, not observed
latency, production cost, a shipped planner, or authorization to move data.

## Public modules, errors, and bounds

Verified against `lib.rs`, `clock.rs`, `journal.rs`, and `verify.sh`:

- **Root (`lib.rs`)**: `Direction { from: u16, to: u16 }`,
  `Outcome::{Delivered, Partitioned}`, `Observation { arrival, sequence,
  direction, message_id, outcome }`, and `Plan` (`new`, `fork`,
  `partition`, `remove_partition`, `set_link_timing`, `clear_link_timing`,
  `remaining_event_slots`, `send`, `send_with_duplicate`, `trace_through`,
  `trace_between`, `observe_between`, `trace`).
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
