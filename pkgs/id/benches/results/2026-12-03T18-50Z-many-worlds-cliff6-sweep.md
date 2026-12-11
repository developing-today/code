# Many-worlds command latency by world count (#18847 cliff 6)

- attempted: 2026-12-03, three dispatches
- runs (org-run, GitHub-hosted runner, 4 vCPU, 15 GiB RAM):
  - [47112693156](https://github.com/developing-today/code/actions/runs/47112693156)
    (main `5e36f2cd7`): 100 / 250 / 500 / 1,000 active worlds
  - [47169535662](https://github.com/developing-today/code/actions/runs/47169535662)
    (main `80cfce1b4`): 256 / 257 / 300 / 400 active worlds
  - [47173998094](https://github.com/developing-today/code/actions/runs/47173998094)
    (main `a48b28076`): world count against offered load, and the
    three journal ack modes
- build: `cargo bench` profile (optimized), toolchain 1.99.1
- workload: the existing `many_worlds` workload, unchanged. Each
  case sets `ID_BENCH_MW_ACTIVE_WORLDS` = N, `ID_BENCH_MW_IDLE_WORLDS`
  = 10 N, `ID_BENCH_MW_EVENTS_PER_SECOND` = 20 (unless stated),
  `ID_BENCH_MW_DURATION_SECS` = 10, and both hub ceilings
  (`ID_BENCH_MW_MAX_OPEN_WORLDS`, `ID_BENCH_MW_MAX_SESSIONS`) to
  N + N/10 + 16, so neither ceiling is the wall
- target: command p99 ≤ 50 ms (the `target_p99_ms` the workload prints)

This is a CI-class host, not the reference laptop. The numbers locate
the cliff on this host class; they are not latency commitments.

## The cliff, located

The command p99 never rises toward the 50 ms target. It stays near
2.5 ms up to 270 active worlds, and between 270 and 280 the run
falls off a cliff: input throughput collapses from the offered
~5,400 inputs/s to tens per second, and the timed 10-second load
never finishes.

| Active worlds |  Offered inputs/s | Ack mode | Result                                     | p50 / p95 / p99 (ms)  |
| ------------: | ----------------: | -------- | ------------------------------------------ | --------------------- |
|           100 |             2,000 | sync     | completed in 10.0 s                        | 1.154 / 1.875 / 1.995 |
|           250 |             5,000 | sync     | completed in 10.0 s                        | 1.417 / 2.167 / 2.418 |
|           256 |             5,120 | sync     | completed in 10.0 s                        | 1.329 / 2.077 / 2.352 |
|           257 |             5,140 | sync     | completed in 10.0 s                        | 1.335 / 2.079 / 2.362 |
|           270 |             5,400 | sync     | completed in 10.0 s                        | 1.358 / 2.121 / 2.454 |
|           200 | 6,000 (30/s each) | sync     | completed in 10.0 s                        | 1.429 / 2.199 / 2.564 |
|           280 |             5,600 | sync     | collapsed: 23,759 of 56,000 acked at 85 s  | —                     |
|           300 | 5,100 (17/s each) | sync     | collapsed: 12,347 of 51,000 acked at 85 s  | —                     |
|           300 |             6,000 | sync     | collapsed: ~37 acked/s from 110 s to 175 s | —                     |
|           300 |             6,000 | batched  | collapsed: 7,219 of 60,000 acked at 85 s   | —                     |
|           300 |             6,000 | async    | collapsed: 4,048 of 60,000 acked at 85 s   | —                     |
|           400 |             8,000 | sync     | collapsed: ~20 acked/s from 110 s to 175 s | —                     |
|           500 |            10,000 | sync     | no load task finished in 25 min            | —                     |
|         1,000 |            20,000 | sync     | no load task finished in 25 min            | —                     |

Each completed row also passed the workload's own checks: every
input acknowledged, a checkpoint on every active world, and the
records and sequence intact across idle eviction and reopen.

## What the three runs separate

- **World count, not offered load.** 200 worlds at 30 inputs/s
  (6,000/s) complete cleanly, and 300 worlds at 17 inputs/s
  (5,100/s) collapse. The trigger is how many worlds are active at
  once, not the input rate.
- **Not journal durability.** The collapse is the same in `sync`,
  `batched` and `async` ack modes. `async` does no `fdatasync` on
  the append path at all, so fsync cost is not the cause.
- **Not admission.** Idle and active assembly finish in seconds at
  every size (5,000 idle in 2.4 s and 500 leases in 1.1 s at the
  500 tier), and no lease was refused.
- **Thread census at the stall** (`/proc/<pid>/task`, 90 s in): the
  process holds about N + 10 threads named `tokio-rt-worker` (271 of
  them at 280 worlds, 294 at 300), nearly all in a futex wait, each
  using a few tenths of a CPU-second, with the whole process near
  one core on a 4-vCPU host.

## Likely mechanism (not yet confirmed)

Every guest call runs under `tokio::task::block_in_place` and then
waits, synchronously, for a permit from the process-wide guest burn
budget (`GuestBurnBudget::acquire_charged`,
`crates/id-worlds/src/guest_burn.rs`). The default bound is
`available_parallelism() - 2`, which is 2 on this host. A waiting
call parks its whole OS thread on one shared `Condvar`, and every
release wakes all waiters with `notify_all`. With N worlds active,
up to N threads sit on that `Condvar`, so each permit hand-off wakes
up to N threads that each retake the mutex and go back to sleep.
That cost grows with N per grant, which fits a sharp, load-independent
threshold in world count and the thread census above. Confirming it
needs a run with a higher burn bound or a targeted wake; that is
filed as follow-up work rather than assumed here.

## Earlier walls this explains

The 2026-11-27 and 2026-11-30 100x records
(`2026-11-27T02-55Z-many-worlds-100x-wall.md`,
`2026-11-30T15-11Z-many-worlds-100x-rerun-load-tasks-wall.md`) saw
assembly finish and then zero load tasks complete. That matches this
cliff at 10,000 active worlds: the same collapse, far past its
threshold.
