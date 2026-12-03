# Many-worlds after the guest burn wake fix (#19335, cliff 6 re-run)

- attempted: 2026-12-03, one dispatch
- run (org-run, GitHub-hosted runner, 4 vCPU):
  [47179264159](https://github.com/developing-today/code/actions/runs/47179264159),
  at commit `d392a9902`, the head of
  [#19336](https://github.com/developing-today/code/pull/19336)
  (merged to main as `db251c62b`)
- build: `cargo bench` profile (optimized), toolchain 1.99.1
- workload: `many_worlds`, unchanged, with the same settings as the
  [cliff 6 sweep](2026-12-03T18-50Z-many-worlds-cliff6-sweep.md):
  `ID_BENCH_MW_ACTIVE_WORLDS` = N, `ID_BENCH_MW_IDLE_WORLDS` = 10 N,
  `ID_BENCH_MW_EVENTS_PER_SECOND` = 20, `ID_BENCH_MW_DURATION_SECS` = 10,
  both hub ceilings at N + N/10 + 16, journal ack mode `sync`

This is a CI-class host, not the reference laptop. The numbers show
the change in the curve's shape on this host class; they are not
latency commitments.

## Result

The fix in #19336 gives each guest burn waiter its own wake signal,
so a release wakes only the waiter the grant rule names. The cliff
between 270 and 280 active worlds is gone: 300 and 400 active worlds,
which collapsed before the fix, now finish the 10-second load on time
with the same latency as 270.

| Active worlds | Offered inputs/s | Before the fix                                     | After: result                 | After: p50 / p95 / p99 (ms) |
| ------------: | ---------------: | -------------------------------------------------- | ----------------------------- | --------------------------- |
|           270 |            5,400 | completed, p99 2.454 ms                            | completed in 10.0 s           | 1.320 / 2.058 / 2.323       |
|           300 |            6,000 | collapsed: ~37 acked/s                             | completed in 10.0 s           | 1.333 / 2.069 / 2.350       |
|           400 |            8,000 | collapsed: ~20 acked/s                             | completed in 10.0 s           | 1.424 / 2.212 / 2.593       |
|         1,000 |           20,000 | no load task finished in 25 min                    | all 200,000 acked in 244.9 s  | 119,230 / 225,450 / 234,433 |

Each completed row passed the workload's own checks.

## What is left at 1,000 active worlds

At 1,000 active worlds the run no longer stalls, but it is far past
this host's capacity: it acknowledged about 820 inputs/s against
20,000 offered, so commands queued for minutes and the p99 above is
queueing time, not service time. Input acknowledgement itself stayed
near 1.1 to 1.8 ms (p50 to p99). Sustained throughput at 1,000 worlds
is also well below the 8,000 inputs/s that 400 worlds sustained, so
a second, smaller superlinear cost remains between 400 and 1,000
active worlds. Locating it needs a sweep between those counts; this
run does not separate it from plain overload.
