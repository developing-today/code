# Namespace resolution after the lookup and merge fixes (#18847 cliff 5)

- attempted: 2026-12-07, two dispatches on Blacksmith (4 vCPU)
- before: run
  [47874230727](https://github.com/developing-today/code/actions/runs/47874230727)
  at `9d9362e756` (bench change only, resolver as on main)
- after: run
  [47874236182](https://github.com/developing-today/code/actions/runs/47874236182)
  at `d0749b85fd` (registry lookups by binary search, search rows
  merged by map, allocation-free ASCII text match); the same run
  passed `cargo test -p id-sync --lib` for the resolver, registry,
  registry query and discovery join modules (66 tests)
- build: `cargo bench` profile (optimized)
- workload: `namespace_resolution` as in the
  [2026-12-04 record](2026-12-04T00-40Z-namespace-resolution-cliff5.md),
  plus a browse (`search` with an empty query, every live world once)
  and an attributed search (`attributed_search` for one sampled name,
  with every layer's standing). Oracles: every lookup resolves to the
  declared winner, the browse returns exactly N worlds in name order at
  seq 3, and each attributed row is the sampled world at seq 3 with all
  three layers listing it. Every case met its oracle.

## Lookups (all layers up, p50 / p99 ms)

| Entries | Search before           | Search after  | Arbitrate before      | Arbitrate after |
| ------: | ----------------------- | ------------- | --------------------- | --------------- |
|   1,000 | 0.130 / 0.200           | 0.053 / 0.092 | 0.098 / 0.137         | 0.091 / 0.114   |
|  10,000 | 1.086 / 2.510           | 0.504 / 1.021 | 0.123 / 0.279         | 0.090 / 0.119   |
|  30,000 | 3.319 / 12.138          | 1.950 / 4.048 | 0.400 / 1.390         | 0.112 / 0.165   |
| 100,000 | 13.330 / 14.524 (Dec 4) | 5.493 / 7.801 | 0.877 / 1.606 (Dec 4) | 0.116 / 0.145   |

## Browse and attributed search (p50 ms)

| Entries | Browse before | Browse after | Attributed before | Attributed after |
| ------: | ------------: | -----------: | ----------------: | ---------------: |
|   1,000 |         1.127 |        0.120 |             1.104 |            0.097 |
|   3,000 |         7.832 |        0.390 |            10.012 |            0.291 |
|  10,000 |        90.149 |        1.814 |           113.733 |            1.347 |
|  30,000 |     1,274.013 |       13.551 |         1,355.814 |           12.588 |
| 100,000 |       not run |       46.541 |           not run |           30.219 |

## What it shows

Before the fix a browse and an attributed search were quadratic in the
namespace: each world was merged into the result rows by a scan of
every row so far, so tripling the namespace from 10⁴ to 3 × 10⁴ took a
browse from 90 ms to 1.27 s. The attributed search paid that merge even
for a one-name query, because it builds the union of worlds before it
filters. With a map from world to row both are linear: 13.6 ms and
12.6 ms at 3 × 10⁴, 47 ms and 30 ms at 10⁵. The 10⁵ "before" cases were
not run; on the measured curve they would take about 14 s each.

Arbitration no longer grows with the namespace. Each layer's offer now
binary-searches the list's world-key order (which `verify` already
enforces), so arbitrate stays near 0.1 ms from 10³ to 10⁵ where it had
reached 0.9 ms.

Search for one name is still a scan of every listed entry, now without
allocating a lowercased copy of each field: about 18 ns per entry
(5.5 ms over 3 × 10⁵ entries), down from about 44 ns. Removing that term
needs a text index over names and descriptions; this change does not
add one. These are CI-class numbers that give the curve's shape, not
latency commitments.
