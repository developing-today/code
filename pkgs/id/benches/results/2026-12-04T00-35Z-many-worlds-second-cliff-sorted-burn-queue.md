# Many-worlds second cliff: the guest burn grant scan (#19350)

- attempted: 2026-12-03 to 2026-12-04, org-run on GitHub-hosted runners (4 vCPU)
- build: `cargo bench` profile (optimized) and `cargo test --release`, toolchain 1.99.1
- workload: `many_worlds`, unchanged, with the same settings as the
  [cliff 6 sweep](2026-12-03T18-50Z-many-worlds-cliff6-sweep.md):
  `ID_BENCH_MW_ACTIVE_WORLDS` = N, `ID_BENCH_MW_IDLE_WORLDS` = 10 N,
  `ID_BENCH_MW_DURATION_SECS` = 10, both hub ceilings at N + N/10 + 16,
  journal ack mode `sync`, guest burn bound auto-sized (2 on 4 vCPU)
  unless a row says otherwise

This is a CI-class host, not the reference laptop. The numbers show
the change in the curve's shape on this host class; they are not
latency commitments.

## Result

Past a load knee near 9,000 to 10,000 offered inputs/s, `many_worlds`
throughput used to fall as load grew, down to about 800 to 1,600
acknowledged inputs/s, with idle CPU. The cause was the guest burn
budget's grant scan: every release, wake and grant check walked
every queued call under the budget's lock. The longer the queue, the
slower each grant, so the queue grew faster. Raising the burn bound
from 2 to 4 did not help, because the lock, not the permits, was the
limit.

Keeping the queue in grant order removed the scan. Throughput now
holds at about 6,700 to 7,000 inputs/s from 400 to 1,000 active
worlds instead of falling with load.

| Active worlds | Offered inputs/s | Before: acked inputs/s | Before: p99 | After: acked inputs/s | After: p50 / p99 (ms) |
| ------------: | ---------------: | ---------------------: | ----------- | --------------------: | --------------------- |
|           400 |           10,000 |            1,509–1,638 | 50.6–55.8 s |                 6,839 | 2,164 / 4,586         |
|           500 |           10,000 |                    967 | 92.7 s      |                 6,842 | 2,197 / 4,585         |
|           700 |           14,000 |                not run | not run     |                 6,683 | 5,342 / 10,817        |
|         1,000 |           20,000 |                   ~820 | 234.4 s     |                 7,050 | 9,344 / 18,238        |

Every row is past this host's capacity, so the latencies are
queueing time, not service time. Before the fix, a run past the knee
took 60 to 245 seconds to drain its 10-second load. After it, every
run drained within 15 to 29 seconds. Each completed row passed the
workload's own checks.

## Grant rate by queue length

`guest_burn::tests::grant_rate_by_waiter_count` (ignored; run with
`--release --ignored --nocapture`) holds a bound-2 budget under W
threads that each take a permit, spin 100 µs and settle.

| Waiters | Before: own accounts | Before: one account | After: own accounts | After: one account |
| ------: | -------------------: | ------------------: | ------------------: | -----------------: |
|       8 |               18,204 |              18,060 |              18,124 |             17,952 |
|      50 |               16,822 |              17,406 |              18,080 |             18,044 |
|     100 |               15,472 |              16,246 |              17,885 |             18,138 |
|     200 |               11,928 |              14,175 |              17,883 |             17,922 |
|     400 |                6,664 |              10,496 |              17,802 |             17,818 |
|     800 |                2,676 |               4,926 |              17,274 |             17,635 |

Grants per second. 20,000 is the ceiling for two permits held 100 µs each.

## Burn counters at 400 worlds × 25 inputs/s, before the fix

The `profile many_worlds_burn` line added in #19416 showed about 3
guest calls per input, nearly every call waiting for a permit, and
yields in the hundreds. Bound 4 kept all four permits busy and
sustained 1,445 to 1,537 inputs/s against 1,491 to 1,638 at bound 2.

## Runs

- before, 400 worlds × 25/s, bounds 0/4/2/0/4:
  [47228146165](https://github.com/developing-today/code/actions/runs/47228146165)
  at `39fbfef9d`
- before, 500 worlds × 20/s:
  [47224057391](https://github.com/developing-today/code/actions/runs/47224057391)
  at `6cc9174bb`
- before, 1,000 worlds × 20/s: the
  [cliff 6 re-run](2026-12-03T19-16Z-many-worlds-cliff6-after-burn-wake.md)
- grant rate before:
  [47232050636](https://github.com/developing-today/code/actions/runs/47232050636)
  at `ecf8f4cd7`
- after, sweep:
  [47234143641](https://github.com/developing-today/code/actions/runs/47234143641)
  at `3ed7e9132`
- grant rate after and tests:
  [47234213094](https://github.com/developing-today/code/actions/runs/47234213094)
  at `ada17e220`

## 2026-12-06 Update: after merging main's aging and call classes

Main changed the burn budget while this fix waited: calls are now
classed short or long, a call waiting past 100 ms is promoted oldest
first, more calls yield at turn boundaries, and the auto-sized bound
is one eighth of the cores (1 on this 4-vCPU host). Main still ranked
waiters by scanning every one under the lock. The sorted queue now
files each account's calls per class and keeps each account's oldest
call in age order for the aging rule, so a grant is still a walk to
the first account with room.

Same workload and host class, run side by side on 2026-12-06:

| Active worlds | Offered inputs/s | Main: result                           | This fix: acked inputs/s | This fix: p50 / p99 (ms) |
| ------------: | ---------------: | -------------------------------------- | -----------------------: | ------------------------ |
|           400 |           10,000 | 199 inputs acked in 595 s, then killed |                    8,782 | 522 / 1,375              |
|           700 |           14,000 | killed at 600 s                        |                    8,199 | 3,487 / 7,196            |
|         1,000 |           20,000 | about 600/s, killed at 600 s           |                    8,343 | 6,773 / 14,100           |

The grant-rate measurement stays flat with the merged rules: 16,542
grants/s at 8 waiters and 14,718 at 800 with each waiter on its own
account; 16,572 and 16,004 with one shared account.

- main sweep:
  [47629160982](https://github.com/developing-today/code/actions/runs/47629160982)
  at `e5f657aaf`
- this fix, sweep:
  [47629158926](https://github.com/developing-today/code/actions/runs/47629158926)
  at `e6e64c976`
- this fix, tests and grant rate:
  [47629141047](https://github.com/developing-today/code/actions/runs/47629141047)
  at `e6e64c976`
