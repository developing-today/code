# Many-worlds grant-order thread sweep (#19350)

- measured: 2026-12-05, on a GitHub-hosted Linux runner through Fleet
- target commit: `8bb2bdcdd2813fcf1d2eedf49ccf2d14d6ef84da` (PR #19452)
- build: optimized `cargo bench` profile, toolchain 1.99.1
- workload: `many_worlds`, unchanged, with the same settings as the
  cliff 6 sweep: `ID_BENCH_MW_ACTIVE_WORLDS` = N,
  `ID_BENCH_MW_IDLE_WORLDS` = 10 N,
  `ID_BENCH_MW_EVENTS_PER_SECOND` = 20,
  `ID_BENCH_MW_DURATION_SECS` = 10, both hub ceilings at N + N/10 + 16,
  journal ack mode `sync`, guest burn bound auto-sized (2)
- thread census: number of tasks in `/proc/<world_bench-pid>/task`, sampled
  once per second during the load phase

## Result

Throughput stays near 7,000–7,400 acknowledged inputs/s from 500 through
800 active worlds while offered load rises from 10,000 to 16,000 inputs/s.
The grant-order change avoids the previous tenfold fall past the load knee.
The runner remains below the offered rate at every tier, so these rows show
the post-fix plateau under overload rather than a claim that all offered
inputs were acknowledged on time.

| Active worlds | Offered inputs/s | Acknowledged inputs/s | Input ack p99 (ms) | Load elapsed (s) | Thread samples | Max threads |
| ------------: | ---------------: | --------------------: | -----------------: | ---------------: | -------------: | ----------: |
|           500 |           10,000 |               7,276.5 |            107.270 |           13.743 |             16 |         518 |
|           600 |           12,000 |               7,050.4 |            144.133 |           17.020 |             20 |         518 |
|           700 |           14,000 |               7,217.9 |            186.968 |           19.396 |             23 |         518 |
|           800 |           16,000 |               7,404.0 |            305.311 |           21.610 |             25 |         518 |

The measured thread maximum remained 518 at each tier. This count is for
the benchmark process, including its runtime threads; it is not a count of
guest waiters alone. Each workload exited successfully and passed its own
checks. Input acknowledgement p99 rises with the overloaded queue, while
aggregate acknowledged throughput remains near the same plateau.

## Run

- Fleet run
  [47559216715](https://github.com/developing-today-forks/fleet/actions/runs/47559216715)
  on `developing-today/code` at the target commit above
- Fleet captured the full report in the Actions command log; the run did
  not publish a downloadable `fleet-output` artifact

Reproduction command shape:

```sh
cargo +1.99.1 bench --manifest-path pkgs/id/Cargo.toml --bench world_bench --no-run
target_dir=$(cargo +1.99.1 metadata --manifest-path pkgs/id/Cargo.toml --no-deps --format-version 1 | jq -r '.target_directory')
bin=$(find "$target_dir/release/deps" -maxdepth 1 -type f -perm -111 -name 'world_bench-*' | sort | tail -n 1)
for active in 500 600 700 800; do
  idle=$((active * 10))
  ceiling=$((active + active / 10 + 16))
  ID_BENCH_MW_ACTIVE_WORLDS="$active" \
  ID_BENCH_MW_IDLE_WORLDS="$idle" \
  ID_BENCH_MW_EVENTS_PER_SECOND=20 \
  ID_BENCH_MW_DURATION_SECS=10 \
  ID_BENCH_MW_MAX_OPEN_WORLDS="$ceiling" \
  ID_BENCH_MW_MAX_SESSIONS="$ceiling" \
  "$bin" --only many_worlds
done
```
