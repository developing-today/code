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
cargo test --release --locked
cargo build --release --locked
cargo run --release --locked -- shipyard 1000 10
python3 -I measure.py > samples.ndjson
python3 -I summarize.py < samples.ndjson
```

The arguments are store (`table`, `sparse`, `shipyard`, `flecs`), population
(1,000 or 10,000 without punctuation) and replacement percentage (0, 1, 10).
The sampler pins each process to one available logical CPU. It rotates four
independent trials per case, so every store runs first once. A failed process
invalidates the run. Reject a truncated file (one header and 96 samples expected).

## What changes

- The trace starts saturated in group 0. Group 7 stays empty. Each fixed step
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
- Measure construction separately. Per tick, time mutations including index
  writes, movement, a tagged group query returning sorted identities, and
  canonical export including sorting. Flecs includes Rust/C boundary costs,
  per-command edits, query construction, callbacks and export pair checks.
  Bevy creates query states during construction. This compares these adapters,
  without claiming best possible tuning or an isolated FFI microbenchmark.
- A sorted map independently holds the expected live set. Compare every query
  and every exported field exactly, outside the clock. After tick 20 retain
  the **host** export. Reopen it on the next adapter in the ring
  table → Shipyard → Flecs → sparse → table, and check all 100 remaining ticks
  against the same expected frames. Rebuilds and verification stay untimed.

## Reading the data

The summary gives size, replacement percentage, store, construction, four
phases in header order, tick median, tick p95, low and high median ticks (all
in µs) and peak KiB. Values except the range use the median across processes.

The header identifies the source revision, CPU, affinity and compiler.
Each process reports accepted entities, replacement percentage, replay target,
worker count, build nanoseconds, and Linux peak resident KiB through the first
run. Peak includes the precomputed oracle, action tape, allocator and adapter.
It cannot be read as component bytes alone. `tick_ns` keeps the four raw times
in header order. The median and nearest-rank p95 vectors add a fifth entry
for the per-tick sum. These sums exclude presentation, network and input.
