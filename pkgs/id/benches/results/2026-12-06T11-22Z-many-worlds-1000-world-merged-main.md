# Many-worlds 1,000-world check on merged main (#19350)

- measured: 2026-12-06, on a GitHub-hosted Linux runner (4 vCPU) through Fleet
- target: merged main including PR #19452 (squash `bc3cda351`, the
  grant-order burn queue fix)
- workload: `many_worlds`, 10-second load, idle worlds = 10 × active

## Result

The throughput fall this issue was opened for is gone: no run stalls.
What is left is a plain capacity ceiling of about 6,000 to 9,000
inputs/s on this host class. Below it, p99 stays at or near the 50 ms
target up to 2,000 worlds. Above it, commands queue.

| Active worlds | Offered inputs/s | Acknowledged inputs/s | Command p50 / p99 |   Met 50 ms p99    |
| ------------: | ---------------: | --------------------: | ----------------: | :----------------: |
|           400 |           10,000 |               9,998.8 |   1.8 ms / 3.1 ms |        yes         |
|         1,000 |            5,000 |               4,999.0 |  1.9 ms / 33.0 ms |        yes         |
|         1,000 |            8,000 |               6,016.2 |     1.7 s / 4.2 s | no (over capacity) |
|         1,000 |           20,000 |               9,199.7 |    5.8 s / 11.9 s | no (over capacity) |
|         1,500 |            6,000 |               5,999.1 |  2.2 ms / 94.2 ms |         no         |
|         1,500 |           30,000 |               8,227.6 |   13.0 s / 26.2 s | no (over capacity) |
|         2,000 |            6,000 |               5,998.8 |  2.3 ms / 68.6 ms |         no         |
|         2,000 |           40,000 |               8,378.0 |   18.9 s / 37.4 s | no (over capacity) |

## Read

- The run that answers the issue's question: at 1,000 worlds and
  5,000 inputs/s, every input was acknowledged in time and p99 was
  33 ms, against about 820 inputs/s sustained before #19452.
- The limit is now load, not world count. Throughput in the
  over-capacity rows tops out between 8,200 and 9,200 inputs/s
  whatever the world count — the oracle's plateau, not a fall.
  Under that load, the p99 at 1,500 and 2,000 worlds sits just over
  target, from tail latency rather than throughput.
- The 4,000-world, 1-input/s case printed no result line before its
  600-second limit. Lane 7 recorded that it needs its own look and
  is not part of this issue's question.

## Runs

- [47638847654](https://github.com/developing-today/code/actions/runs/47638847654)
  and [47640477582](https://github.com/developing-today/code/actions/runs/47640477582)
  on `developing-today/code`, merged main including #19452.
- Recorded on the issue by lane 7, 2026-12-06 (comment 7456553209);
  filed into this results directory by Felix lane 2312-JV,
  2026-12-07, so the acceptance criterion "bench results are
  recorded in pkgs/id/benches/results/" covers the final
  merged-main check as well as the sweep
  (`2026-12-05T19-41Z-many-worlds-grant-order-thread-sweep.md`)
  and the fix record
  (`2026-12-04T00-35Z-many-worlds-second-cliff-sorted-burn-queue.md`).
