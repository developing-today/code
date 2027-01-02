# Flock churn

This standalone experiment for [#22771](https://github.com/developing-today/code/issues/22771)
compares structural changes and membership queries. [Flock Lab](../flock-lab/README.md)
measures a fixed population. No viewer, network or CLI dependency is required here.

A deterministic synthetic tape replaces one generation at a time, reassigns
groups and changes tags. Each host must match the sorted-map reference for every
exported row and every query result. Run one worker per process to separate
per-engine peak memory and execution time. Keep the simpler option when ranges
overlap.

## Reproduce

Run this optional Cargo workspace from `pkgs/id/examples/flock-churn` on
x86-64 Linux, with the ID Rust toolchain, a C compiler and Python 3.10+.

```sh
nix develop ../../ --command cargo test --release --locked
nix develop ../../ --command cargo build --release --locked
nix develop ../../ --command cargo run --release --locked -- shipyard 1000 10 8
python3 -I measure.py > samples.ndjson
python3 -I summarize.py < samples.ndjson
```

The arguments are store (`table`, `sparse`, `shipyard`, `flecs`), population
(1,000 or 10,000 without punctuation), replacement percentage (0, 1, 10) and
group count (2, 8, 32; optional for a single run, default 8). For `flecs`, a
six-argument form (`id-flock-churn flecs <1000|10000> <0|1|10> <2|8|32>
<per-call|held> <none|auto|all>`) selects query lifetime and cache kind.
Invalid arguments print usage to stderr and exit with code 2. The sampler pins
each process to one available logical CPU. It rotates four independent trials
per case, so every store runs first once. A failed process invalidates the run.
Reject a truncated file (one header and 288 samples expected). The harness in
[`src/main.rs`](src/main.rs) fixes `GROUPS = 8`, `TICKS = 120`, and
`CHECKPOINT = 20`, and includes 10 unit tests (`#[test]`) covering dense slot
export ordering and validation, slot reuse, 100-tick checkpoint replay, missing
tick and duplicate generation rejection, and Flecs query lifetime/cache parity
against the sorted-map oracle.

## What changes

- The trace starts saturated in group 0. The last group (for example, group 7
  at the default 8 groups) stays empty. Each fixed step
  deletes and respawns exactly the chosen percentage using the same slot with
  an incremented generation. A live identity is the pair of slot and generation.
  Slot probes stride by 7,919, coprime to both population sizes.
- After replacements, another pass sets membership and tag presence on 10%
  of slots. Every fifth assignment explicitly repeats its current group.
  At 0% replacement there is still membership and tag traffic. Update uses
  wrapping integer motion driven by group and generation. This isolates churn
  from the spatial field and Roc steering in the live demo.
- Each store uses the same slot index and ordered tape. Both Bevy variants keep
  bodies in tables and differ in marker storage. Shipyard uses sparse sets.
  Flecs maintains group pairs alongside the body group and queries those pairs
  with the tag. Its index stores the previous group for exact pair removal.
- Group cardinality is varied independently at 2, 8 and 32 groups. The last
  group remains empty; assignments spread evenly over the others. This makes
  fragmentation and query selectivity visible without changing the fixed
  entity count, tags or replacement tape.
- The Flecs query-lifetime axis compares a query built and dropped for each
  group lookup with one query per group held for the full run. Each lifetime is
  tested with the pinned `flecs_ecs` 0.2.2 cache kinds `none`, `auto` and `all`.
  The sorted-map oracle checks every tagged `(slot, generation)` result on every
  tick, including empty groups, replacement and replay. Per-call query creation
  and destruction are inside the query phase (with creation also broken out as
  `query_create_ns`); held-query construction, first-iteration warmup and
  destruction are reported as `query_setup_ns`, `query_warmup_ns` and
  `query_destroy_ns`. Cache maintenance caused by
  structural edits remains in `apply_ns`; none of these costs is attributed to
  relationship storage.
- Measure construction separately. Per tick, time mutations including index
  writes, movement, a tagged group query returning sorted identities, and two
  canonical exports: collect-then-sort by slot, and collect-then-place into a
  dense slot buffer. Both include host iteration and destination allocation;
  the dense path rejects duplicate or missing slots. Flecs includes Rust/C
  boundary costs, per-command edits, query construction, callbacks and export
  pair checks. Bevy creates query states during construction. This compares
  these adapters, without claiming best possible tuning or an isolated FFI
  microbenchmark.
- A sorted map independently holds the expected live set. Compare every query
  and every exported field exactly, outside the clock. After tick 20 retain
  the **host** export. Reopen it on the next adapter in the ring
  table → Shipyard → Flecs → sparse → table, and check all 100 remaining ticks
  against the same expected frames. Rebuilds and verification stay untimed.

## Reading the data

The summary gives size, replacement percentage, group count, store,
construction, five phases in header order (including sorted and dense exports),
tick median, tick p95, low and high median ticks (all in µs) and peak KiB.
Values except the range use the median across processes.

The header identifies the source revision, CPU, affinity and compiler.
Each process reports store (`host`), replay target (`reopen`), accepted
entities (`accepted`), replacement percentage (`replace_percent`), group count
(`groups`), worker count (`workers`), query plan (`query_lifetime` as
`per_call` or `held`, `query_cache` as `none`, `auto`, or `all`), build
nanoseconds (`build_ns`), query lifecycle counters (`query_setup_ns`,
`query_warmup_ns`, `query_create_ns`, `query_destroy_ns`), and Linux peak
resident KiB (`peak_kib`) through the first
run. Peak includes the precomputed oracle, action tape, allocator and adapter.
It cannot be read as component bytes alone. `tick_ns` keeps the five raw times
in header order. The median and nearest-rank p95 vectors add a sixth entry
for the per-tick sum. These sums exclude presentation, network and input.

## Fleet measurements

[Measured source](https://github.com/developing-today/code/commit/663e35f6341e327fcd71f1928f33d07efdf9eb31)
and [Fleet run](https://github.com/developing-today/fleet/actions/runs/49018889840/job/150775517257)
on one logical CPU (Intel Xeon 6975P-C, Rust 1.99.1). [Raw samples](samples.ndjson) include the lock and executable
digests. All 96 processes matched the oracle for 120 ticks and on 100 further
replayed ticks after switching stores. The [initial verification](https://github.com/developing-today/fleet/actions/runs/49018292347/job/150773586958)
passed its model checks but failed to locate Cargo's shared target directory
before sampling. The measurements here use the corrected path.

The table below is the original four-phase sorted-export baseline from the
checked-in `samples.ndjson` (96 samples, eight groups); it predates the
dense-export comparison and the three group counts above. Because
`summarize.py` requires five-phase (`len(median_ns) == 6`) records (for
`[8]` or `[2, 8, 32]` group counts), regenerate `samples.ndjson` with
`measure.py` before running `summarize.py`. Times are in µs. The
range spans the four independent median tick times. Tick p95 is the median of
four process p95s. The median of phase sums and the sum of phase medians can
differ.

|  Live | Replaced | Store    |   Build |  Apply |  Move | Query | Export |   Tick |    p95 |         Range | Peak KiB |
| ----: | -------: | -------- | ------: | -----: | ----: | ----: | -----: | -----: | -----: | ------------: | -------: |
|  1000 |       0% | table    |  133.98 |   4.88 |  1.04 |  3.06 |  19.58 |  28.62 |  38.65 |   28.14–28.91 |   8760.0 |
|  1000 |       0% | sparse   |  131.54 |   3.88 |  1.01 |  3.18 |  20.01 |  28.08 |  37.52 |   27.99–28.41 |   8748.0 |
|  1000 |       0% | shipyard |   72.13 |   5.41 |  0.72 |  4.21 |   3.83 |  14.17 |  16.63 |   13.91–14.42 |   8532.0 |
|  1000 |       0% | flecs    | 2490.45 |  22.61 |  1.91 |  2.97 |   38.6 |  66.06 |  79.38 |    65.69–66.8 |  10892.0 |
|  1000 |       1% | table    |  136.09 |   5.63 |  1.03 |  2.85 |  19.78 |  29.44 |  39.41 |    29.27–29.5 |   8748.0 |
|  1000 |       1% | sparse   |  129.39 |   4.65 |  1.01 |  3.02 |   20.0 |  28.71 |   38.7 |   28.59–29.26 |   8778.0 |
|  1000 |       1% | shipyard |   68.47 |   5.95 |  0.71 |  4.07 |  20.82 |  31.54 |  38.09 |   31.36–31.66 |   8664.0 |
|  1000 |       1% | flecs    |  2442.4 |  25.18 |  1.93 |   2.9 |  38.66 |  69.03 |  81.89 |   68.09–69.25 |  11020.0 |
|  1000 |      10% | table    |  130.59 |  11.16 |  1.04 |  1.73 |  20.01 |  34.15 |  49.37 |   33.28–34.68 |   9560.0 |
|  1000 |      10% | sparse   |  131.75 |  10.18 |  1.01 |  1.83 |  19.98 |  33.34 |  47.25 |   33.25–33.52 |   9506.0 |
|  1000 |      10% | shipyard |   70.18 |  11.27 |  0.72 |   2.5 |  20.49 |  35.15 |  45.29 |   34.84–35.58 |   9098.0 |
|  1000 |      10% | flecs    | 2467.88 |  47.06 |  1.95 |  2.27 |  39.26 |  91.26 | 104.44 |   90.29–91.68 |  11510.0 |
| 10000 |       0% | table    | 1178.42 |  59.58 | 10.59 | 29.44 | 252.35 | 354.88 | 382.54 | 351.16–361.94 |  60036.0 |
| 10000 |       0% | sparse   | 1112.28 |   58.2 | 10.63 | 31.43 | 256.21 | 358.89 | 394.18 |  357.03–361.8 |  59938.0 |
| 10000 |       0% | shipyard |  660.68 |  55.49 |  7.72 | 43.16 |  36.67 | 142.61 | 168.47 | 140.54–145.41 |  58572.0 |
| 10000 |       0% | flecs    | 5273.19 | 222.81 | 10.82 | 20.02 | 431.03 | 685.04 | 718.25 | 680.18–688.78 |  61114.0 |
| 10000 |       1% | table    | 1182.74 |  75.51 | 10.81 | 27.68 | 251.77 | 369.17 | 451.69 | 365.42–488.11 |  61820.0 |
| 10000 |       1% | sparse   | 1130.68 |  72.08 | 10.87 | 29.56 | 251.94 |  368.8 | 448.47 | 365.56–372.87 |  61928.0 |
| 10000 |       1% | shipyard |  684.67 |  64.33 |  7.95 | 42.64 | 250.15 | 368.02 | 390.73 | 366.89–382.04 |  59836.0 |
| 10000 |       1% | flecs    |  5230.6 |  252.9 | 10.75 | 18.58 | 426.37 | 710.78 | 743.24 | 707.24–717.18 |  62146.0 |
| 10000 |      10% | table    | 1208.89 | 152.74 | 11.09 | 12.75 | 252.01 | 432.05 | 505.42 | 425.76–436.43 |  67930.0 |
| 10000 |      10% | sparse   | 1117.31 | 158.85 | 11.35 | 13.78 | 255.94 | 443.72 | 515.04 | 438.65–448.32 |  67562.0 |
| 10000 |      10% | shipyard |  664.39 |  119.0 |  7.86 | 19.23 | 251.81 |  403.2 | 435.79 | 401.24–410.84 |  62914.0 |
| 10000 |      10% | flecs    | 5208.92 | 476.08 | 11.45 |  9.74 | 433.64 | 929.42 | 974.82 | 925.93–930.99 |  65426.0 |

**Decision.** Keep the simple Bevy table marker as the reference. At 10,000
birds with 1% replacement the observed ranges for both Bevy variants and
Shipyard overlap. Shipyard had the lowest median at 10% replacement, 403 µs
versus 432 µs for table. At 0% much of its lead came from a 37 µs export,
rising to 250 µs at 1%. A workload that exports less often needs a new run.

Flecs gave the shortest tagged membership query at 10,000 in each scenario.
At 10% replacement its 9.74 µs query came with 476 µs of edits and 434 µs of
export. Try batched pair updates and amortized export before using it as the
default. These tiny synthetic bodies do not predict physics, graphics or
multi-worker scheduling.

## Flecs query lifetime and cache modes

The query comparison is a separate experiment so it does not change the
existing four-store baseline. Run the oracle, build and four trials for every
population, replacement rate, group count, query lifetime and cache kind on a
Fleet runner. The command publishes raw and summarized output with the Fleet
artifact:

```sh
fleet queue dispatch --repo developing-today/code --ref <pushed-ref> \
  --command 'mkdir -p "$GITHUB_WORKSPACE/target/fleet-output" && cd pkgs/id/examples/flock-churn && cargo test --release --locked flecs_query_lifetimes_and_cache_modes_match_sorted_map_oracle && cargo build --release --locked && python3 -I measure-query.py > "$GITHUB_WORKSPACE/target/fleet-output/query-samples.ndjson" && python3 -I summarize-query.py < "$GITHUB_WORKSPACE/target/fleet-output/query-samples.ndjson" > "$GITHUB_WORKSPACE/target/fleet-output/query-summary.txt"' \
  --dispatch --json
```

`query-samples.ndjson` keeps every process result and environment fingerprint;
`query-summary.txt` is the compact generated view. `query_setup_ns`,
`query_warmup_ns` and `query_destroy_ns` are outside the per-tick phase totals
for held queries. For per-call queries, creation and destruction are already
included in `query` and are also broken out for diagnosis. All cache kinds are
run for both lifetimes; if a pinned binding or query-shape combination fails,
keep the error in the raw record and do not substitute a different cache
policy.

## Package pins, CLI contract, and query harness schema

Verified against `Cargo.toml` (`id-flock-churn`, Rust edition 2024),
`src/main.rs`, `measure.py`, `summarize.py`, `measure-query.py`, and
`summarize-query.py`:

- **Pinned dependencies**: `bevy_ecs = "=0.19.1"` (`default-features = false`,
  `features = ["std"]`), `shipyard = "=0.11.5"` (`default-features = false`,
  `features = ["std", "proc"]`), and `flecs_ecs = "=0.2.2"`.
- **CLI forms (`src/main.rs`)**:
  - `id-flock-churn <table|sparse|shipyard|flecs> <1000|10000> <0|1|10> [2|8|32]`
  - `id-flock-churn flecs <1000|10000> <0|1|10> <2|8|32> <per-call|held> <none|auto|all>`
  - Note that the CLI takes hyphenated `per-call`, while emitted JSON records
    `"query_lifetime": "per_call"` (or `"held"`).
- **Phase vector (`fields_ns`)**: `["apply", "update", "query",
"export_sorted", "export_dense"]` (5 entries per tick across 120 ticks;
  `median_ns` and `p95_ns` append a 6th entry for the per-tick sum).
- **Query harness (`measure-query.py` / `summarize-query.py`)**: emits 1 header
  (`"experiment": "flecs-query-lifetime-cache"`) plus 432 samples (2
  populations × 3 replacement rates × 3 group counts × 4 trials × 6
  `(lifetime, cache)` plans). Failed child runs are emitted with
  `"status": "failed"`, `exit_code`, and `error`; `summarize-query.py` prints
  any failed records and exits `1`. On full success, `summarize-query.py`
  prints columns `population replace groups lifetime cache build setup warmup
create apply update query export_sorted export_dense destroy tick tick_p95
peak_kib`.

## Host ABI & Platform Contract

- Standalone native Rust (`id-flock-churn`, Rust edition 2024;
  [`Cargo.toml`](Cargo.toml), [`src/main.rs`](src/main.rs)) benchmark with
  native Rust/C FFI bindings to `flecs_ecs = "=0.2.2"` alongside pure-Rust
  `bevy_ecs = "=0.19.1"` and `shipyard = "=0.11.5"`.
- Binds no Roc platform and invokes zero Wasm guest ABI exports — distinct
  from the 14-export [`roc-web-wasm` ABI v1](../roc-web-wasm/ABI.md),
  the 16-export Plaza ABI v1 ([`../roc-world/ABI.md`](../roc-world/ABI.md)),
  and the 3-callback native `x64musl` and `arm64musl` stdio platform
  ([`../roc-stdio/platform.roc`](../roc-stdio/platform.roc)), and
  participates in no capability `wants` negotiation
  ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) /
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
