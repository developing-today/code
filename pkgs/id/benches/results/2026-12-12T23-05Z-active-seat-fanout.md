# One ID World at 64, 128 and 256 active seats

Refs #22839, #22840, #20788 (IDEA-0517).

**Keep the default limit at 256.** Each of two completed runs checked
4,336,640 deliveries from 23,920 chat inputs across six fresh worlds. Every receiver matched
the expected stream. Every journal reopened with the right sequence and
retained events. All four 256-seat worlds refused seat 257.

In the first complete run at a fixed 200 inputs/s, median time to check all recipients rose from
357 µs at 64 seats to 426 µs at 256. At 256 seats and 1,024 inputs/s,
the last recipient missed the next slot for 5 of 10,240 inputs.
On the next run, a transient delay affected the 128-seat case and
18 inputs were late at 256 seats and 1,024 inputs/s. These paced runs
with serial submission cannot establish maximum capacity.

## Measured curve before the shutdown fix

[GitHub-hosted Linux run 49037543645](https://github.com/developing-today-forks/fleet/actions/runs/49037543645) ·
[probe revision](https://github.com/developing-today/code/commit/73dad8e4705a820b0b87d7eaab2b3d3c68681901) ·
Rust 1.99.1 · 4 logical CPUs · two Tokio workers · unoptimized Cargo test profile.

| Seats | Offered/s | Appends | Appends/s | Append p99 (µs) | Ack p99 (µs) | All p50 / p95 / p99 (µs) |
| ----: | --------: | ------: | --------: | --------------: | -----------: | -----------------------: |
|    64 |       200 |    2000 |     200.1 |          ≤ 2000 |          900 |          357 / 708 / 923 |
|    64 |       256 |    2560 |     256.1 |          ≤ 2000 |          850 |          362 / 712 / 877 |
|   128 |       200 |    2000 |     200.1 |          ≤ 2000 |          940 |          379 / 732 / 994 |
|   128 |       512 |    5120 |     512.1 |           ≤ 500 |          703 |          289 / 483 / 756 |
|   256 |       200 |    2000 |     200.1 |          ≤ 2000 |          853 |          426 / 757 / 948 |
|   256 |      1024 |   10240 |    1024.0 |           ≤ 500 |          414 |          229 / 428 / 500 |

| Seats | Offered/s | Deliveries | Due-to-all p99 (µs) | Late / inputs | Peak debt | Checkpoints | Recovered sequence |
| ----: | --------: | ---------: | ------------------: | ------------: | --------: | ----------: | -----------------: |
|    64 |       200 |     128000 |                1045 |      0 / 2000 |         0 |           0 |               2000 |
|    64 |       256 |     163840 |                 976 |      0 / 2560 |         0 |           0 |               2560 |
|   128 |       200 |     256000 |                1076 |      0 / 2000 |         0 |           0 |               2000 |
|   128 |       512 |     655360 |                 832 |      0 / 5120 |         0 |           0 |               5120 |
|   256 |       200 |     512000 |                1038 |      0 / 2000 |         0 |           0 |               2000 |
|   256 |      1024 |    2621440 |                 565 |     5 / 10240 |         0 |           0 |              10240 |

A row's p50/p95/p99 measures time from dispatch to checking all N
receivers. Ack p99 ends at the actor's reply. Due-to-all p99 starts at
the scheduled slot, so a slow previous input still affects the next one.
Late counts inputs whose last delivery missed the next slot. Peak debt
is the largest number of whole slots behind schedule at dispatch. Both
include driver and OS scheduling jitter. They do not measure actor queue
depth. Append p99 is the upper bound of the actor's histogram bucket.
Append/s divides successful chat appends by elapsed time from the first
slot through the final delivery, including pacing and drain time.

## Immediate reopen after the fix

[Run 49038387817](https://github.com/dezren39/fleet/actions/runs/49038387817)
used the same profile, Rust version and CPU count. The shutdown
regression and all six cases passed. The separate formatting check
reported one line-wrap change in the regression test.

| Seats | Offered/s | Appends | Appends/s | Append p99 (µs) | Ack p99 (µs) | All p50 / p95 / p99 (µs) |
| ----: | --------: | ------: | --------: | --------------: | -----------: | -----------------------: |
|    64 |       200 |    2000 |     200.1 |          ≤ 2000 |          809 |          288 / 358 / 854 |
|    64 |       256 |    2560 |     256.1 |          ≤ 2000 |          822 |          299 / 358 / 890 |
|   128 |       200 |    2000 |     200.1 |          ≤ 2000 |          767 |          332 / 437 / 845 |
|   128 |       512 |    5120 |     512.1 |          ≤ 2000 |          700 |          289 / 366 / 788 |
|   256 |       200 |    2000 |     200.1 |          ≤ 2000 |          757 |          410 / 511 / 901 |
|   256 |      1024 |   10240 |    1024.0 |          ≤ 2000 |          667 |          349 / 401 / 806 |

| Seats | Offered/s | Deliveries | Due-to-all p99 (µs) | Late / inputs | Peak debt | Checkpoints | Recovered sequence |
| ----: | --------: | ---------: | ------------------: | ------------: | --------: | ----------: | -----------------: |
|    64 |       200 |     128000 |                 922 |      0 / 2000 |         0 |           0 |               2000 |
|    64 |       256 |     163840 |                 956 |      0 / 2560 |         0 |           0 |               2560 |
|   128 |       200 |     256000 |                 911 |      0 / 2000 |         0 |           0 |               2000 |
|   128 |       512 |     655360 |               56771 |    102 / 5120 |        58 |           0 |               5120 |
|   256 |       200 |     512000 |                 969 |      0 / 2000 |         0 |           0 |               2000 |
|   256 |      1024 |    2621440 |                 870 |    18 / 10240 |         0 |           0 |              10240 |

At 128 seats and 512 inputs/s, p99 after dispatch was 788 µs but p99
from the scheduled slot reached 56,771 µs. The driver fell as many as
58 slots behind. It caught up by the end, so average throughput alone
would hide the stall. The measurements cannot determine its cause.
Repeat with scheduler and disk tracing before attributing the delay to
the actor or drawing conclusions about seat count.

## Shutdown regression

[The initial 64-seat case](https://github.com/dezren39/fleet/actions/runs/49037189170)
failed on immediate reopen. The actor sent the shutdown reply while it
still owned the journal lock. A caller on another worker could wake and
attempt to open the file before the actor dropped it.

[The intermediate run](https://github.com/developing-today-forks/fleet/actions/runs/49037543645)
waited for event-channel closure before opening the journal. That
isolated the teardown race from the delivery measurements. The actor now
drops its state before acknowledging shutdown. The final probe reopens
the file immediately after the reply, while the handle is still alive.

The [shutdown regression](../../crates/id-worlds/tests/world_shutdown.rs)
holds program destruction at a channel gate, checks that the reply is
pending, releases the gate and reopens the file. No sleep or retry is
needed to get the lock.

## What ran

One fresh temporary file and one actor per row. The probe issues N
distinct JOIN + CHAT capabilities, subscribes N in-process receivers,
and rotates through every sender. The fixed 200/s cases isolate the
cost of extra recipients. At four inputs/s per seat both the number of
inputs and the number of recipients per input rise. Each case covers ten seconds of
scheduled traffic. The driver submits one chat at a time and never
moves the next deadline after a late response.

Every acknowledgement must have the expected sequence, sender and
payload. Every receiver must match every acknowledgement, in order,
then close with no extra events. After shutdown the probe reopens the
file, restores the world with the same limits and checks the latest
sequence and retained event suffix. At 256 seats the next issuance must
fail specifically at the participant limit. No production traffic or
configuration changes are involved.

The actor uses the real `FileJournal` in `Batched` mode. Its usual sync
threshold is 64 appends. Setup appends are subtracted from the histogram
and excluded from the elapsed window. No checkpoints occurred in either
run. This run does not quantify checkpoint latency. Reopening after
orderly shutdown does not prove that an unsynced tail survives a crash.

The [earlier sustained profile](2026-12-03T20-30Z-hot-world-sustained-cliff1.md)
used an optimized build and allowed sender count to vary independently of
recipient count. This experiment measures one active capability per seat
and checks absolute deadlines. The two sets of timings cannot be used
for a build-to-build regression comparison.

## Reproduce on Fleet

From the repository root on the fixed revision, submit the following as
the runner command. The [post-fix run](https://github.com/dezren39/fleet/actions/runs/49038387817)
targets [5b9d10c](https://github.com/developing-today/code/commit/5b9d10c9b1c122feea9a07cfc9b2919f43fbf1c6).
To repeat the original workload, use the earlier probe revision above and
omit the separate shutdown regression.

```sh
cd pkgs/id
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
nix develop . --command cargo test --locked -p id-worlds --test world_shutdown
nix develop . --command cargo test --locked -p id-worlds --test hot_world_fanout -- --ignored --nocapture
```

This is an opt-in, in-process diagnostic. It omits transport, session
projection, slow network readers, simultaneous writes and real client
rendering. Before considering a higher limit, repeat on a representative
host in optimized builds with concurrent sessions and bounded slow
readers. Track delivery mismatches and tail delay alongside throughput.
