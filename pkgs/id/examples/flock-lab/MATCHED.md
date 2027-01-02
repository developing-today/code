# Equal CPU budgets for flock traversal

Issue [#22796](https://github.com/developing-today/code/issues/22796) follows the four-path comparison in the [lab](README.md). The question is whether a difference survives giving all stores the same host CPU allowance, spatial field calculation and motion law. Keep that decision separate from the UI. Leave the four original backends selectable.

Use the existing packed serial implementation as a reference. Start each process with a packed snapshot. Construct the target world and bind the query cache to that world. Measure the build, each tick and the first tick after switching. Export each bird's x, y, vx and vy in stable order only after timing. One wrong tuple invalidates the run.

Use the seeded uniform population and a second start with all positions folded into one cell. Resolve the grid before writing positions. Only resolution and movement parallelize, so no unordered floating-point reduction or per-worker scratch grid is necessary.

## Try it

From this directory run

```sh
nix develop ../../ --command cargo run --locked --release --features live,cpu -- --live --workers 4 --ticks 256 --plan ../flock-roc/migration.flock
```

Press 1 for Bevy, 2 for hecs, 3 for the serial packed reference or 4 for parallel packed arrays. The worker setting accepts 1, 2 and 4. For the actual Roc guest follow [the Wasm build instructions](README.md) and use `--features roc,cpu -- --live --workers 4 --wasm ../flock-roc/web/flock.wasm`. Omitting `--workers` keeps the original engine path. The live option sizes the pools. CPU affinity is applied only by the Linux measurement script.

## Reproduce the experiment

```sh
nix develop ../../ --command cargo build --locked --release --features cpu
python3 -I matched.py > /tmp/flock.ndjson
```

[The measured commit](https://github.com/developing-today/code/commit/3a69c012d429b8c0e088cc76104f75af687bfa33) generated its lock on Fleet. To reproduce the source with that exact dependency set use this directory's committed lock. The [raw data](evidence/2026-12-12-matched.ndjson) starts with the compiler, lock and policy digests, CPU, OS and affinity. All 324 fresh processes compared every serialized component byte with the serial oracle. Six reference outputs cover two scenes and three populations. Each six-run group rotates the starting store twice through all three positions. The harness reverses the CPU budget order every other repetition. It requires four logical CPUs in the Linux affinity mask.

Use one CPU for serial execution. With two or four CPUs all paths share a Rayon field pass over independent cells. Bevy uses a cached pair of [world-specific queries](https://docs.rs/bevy_ecs/latest/bevy_ecs/query/struct.QueryState.html) with its own compute pool for movement. The hecs write traversal uses [batches](https://docs.rs/hecs/0.11.2/hecs/struct.QueryBorrow.html#method.iter_batched) of 1,024 with Rayon. Packed movement uses separate position and velocity slices (parallelized with Rayon `.with_min_len(1024)`). Pools are warmed on a throwaway host. The CPU allowance constrains the entire child including any waiting threads. It does not reserve physical cores.

## Results from the four-CPU Fleet runner

[AMD EPYC 9V45, Rust 1.99.1](https://github.com/dezren39/fleet/actions/runs/48914933903). Each cell gives the median million bird updates/s followed by the median p95 tick time in milliseconds, across six independent processes. These are one-million-bird runs of 48 ticks. See the raw data for the 10,000 and 100,000 bird runs of 120 ticks.

| Start   | CPUs |       Bevy ECS |          hecs |         Packed |
| ------- | ---: | -------------: | ------------: | -------------: |
| Uniform |    1 |  33.38 / 34.00 | 35.61 / 31.42 |  35.68 / 33.93 |
| Uniform |    2 |  42.19 / 28.72 | 42.93 / 27.26 |  44.35 / 25.50 |
| Uniform |    4 |  76.89 / 15.55 | 79.99 / 14.10 |  82.47 / 13.06 |
| Cluster |    1 |  86.93 / 12.21 | 91.83 / 11.49 |  96.64 / 11.02 |
| Cluster |    2 | 103.06 / 10.80 | 106.09 / 9.88 | 105.76 / 10.09 |
| Cluster |    4 |  172.45 / 7.34 | 179.93 / 6.16 |  183.63 / 6.05 |

**Recommendation.** Keep all three layouts. On the uniform four-CPU case, observed ranges in millions of updates/s were 72.9–80.6, 76.9–82.1 and 80.5–85.7 respectively. All three overlap. Each store consistently gained from four CPUs on this workload. The cluster leaves many empty cells that the field pass skips and repeatedly accesses a smaller part of the grid. Treat this as a locality experiment. It cannot predict collision or structural-churn performance. The earlier Xeon measurements used different hardware and code paths.

## Reading the data

Each `sum_ns` array contains cumulative nanoseconds for accumulation (including clear), resolution, movement, and the total. Divide by ticks for per-tick means. For four CPUs on the uniform packed case, the medians were 1.91, 2.38 and 7.79 ms. Timed movement includes query traversal and any per-pass hecs borrow. `cache_ns` is the one-time trial setup including binding Bevy queries. `switch_ns` covers exporting the packed source, constructing the target and dropping the source. `switch_to_first_ns` adds setup and the first tick. `peak_kib` is Linux process high-water RSS before verification export, including warmup and migration. Each process records nearest-rank p50, p95 and p99 tick times in nanoseconds. At 48 ticks p99 is the maximum. These short runs cannot establish sustained tail latency or certify a device.

## `--sample` CLI and `id.flock.cpu/1` NDJSON schema

Verified against `src/hosts/matched.rs` and `matched.py`:

- **Worker invocation (`src/hosts/matched.rs`)**:
  `id-flock --sample <oracle|bevy|hecs|packed> <1|2|4> <uniform|cluster> <BIRDS> <TICKS> <NEW_FILE>`
  (requires `--features cpu`). Validates `1 <= BIRDS <= 1_000_000`, `1 <= TICKS <= 256`,
  rejects `parallel` and `oracle` with `workers != 1`, creates `NEW_FILE` exclusively
  (`File::create_new`, writing `BIRDS * 16` little-endian `i32` bytes for `[x, y, vx, vy]`),
  and prints `{"switch_ns":...,"cache_ns":...,"peak_kib":...,"ticks_ns":[...]}` to stdout.
- **Header line (`matched.py`)**: JSON object with `schema` (`"id.flock.cpu/1"`), `source`,
  `compiler`, `os`, `cpu`, `affinity` (first 4 logical CPUs), `cpu_max` (contents of
  `/sys/fs/cgroup/cpu.max` or `null`), `repeats` (`6`), `seed` (`7`), `policy_sha256`,
  `lock_sha256`, and `executable_sha256`.
- **Sample rows (`matched.py`)**: 324 rows (3 `(birds, ticks)` cases `(10_000, 120)`,
  `(100_000, 120)`, `(1_000_000, 48)` × 2 scenes × 6 repeats × 3 CPU budgets × 3 stores).
  Each row strips raw `ticks_ns` and records `scene`, `birds`, `ticks`, `cpus`, `store`,
  `repeat`, `state_sha256`, `switch_ns`, `cache_ns`, `peak_kib`, `first_ns`,
  `switch_to_first_ns`, `p50_ns`, `p95_ns`, `p99_ns`, `sum_ns`, and `updates_s`.

## Host ABI & Platform Contract

- **Pure native CPU mode (`--features cpu`)**: `id-flock --sample` runs as a
  standalone native Rust multi-threaded benchmark (`bevy_ecs = "=0.19.1"`,
  `bevy_tasks = "=0.19.1"`, `hecs = "=0.11.2"`, `rayon = "1.11"`) with zero
  Wasm guest invocations.
- **Live Roc guest mode (`--features roc,cpu`)**: [`src/pilot.rs`](src/pilot.rs)
  enforces a `16 MiB` `.wasm` cap (`LIMIT = 16 * 1024 * 1024`) and drives
  `../flock-roc/web/flock.wasm` via `id_roc_web_guest::Guest`
  ([`../roc-egui/src/guest.rs`](../roc-egui/src/guest.rs)) on the 14-export
  [`roc-web-wasm` ABI v1](../roc-web-wasm/ABI.md) (`web_abi_version`,
  `web_init`, `web_view`, `web_records`, `web_alloc`, `web_update`,
  `web_free`), leaving `web_wants`, `web_layout`, `web_snapshot`,
  `web_restore`, `web_error_ptr`, and `web_error_len` unused (no capability
  negotiation under [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  or [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).
- Distinct from the 16-export Plaza ABI v1
  ([`../roc-world/ABI.md`](../roc-world/ABI.md)) and the 3-callback native
  `x64musl` and `arm64musl` stdio platform ([`../roc-stdio/platform.roc`](../roc-stdio/platform.roc)).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) —
  authoritative inventory of scheduled CI workflows and cron cadences.
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) —
  repository CI workflow covering `pkgs/id` checks.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) —
  flat `r3` Drive patch-series publication and verification protocol.
