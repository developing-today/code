# Graph query cost by graph size and query shape (#18847 cliff 2)

- attempted: 2026-12-07, two dispatches (the first built and ran, but
  its output filter dropped the profile lines)
- run (org-run, Blacksmith runner, 4 vCPU):
  [47827551655](https://github.com/developing-today/code/actions/runs/47827551655)
  (branch head `544371d78`)
- build: `cargo bench` profile (optimized)
- command: `cd pkgs/id && cargo bench --bench world_bench -- --only graph_query_fanout`
  (default sizes and query count). The raw `profile graph_query_fanout`
  lines are in the run's job log.
- workload: `graph_query_fanout`. N assertions in one logical graph over
  N/8 nodes. Every node has out-degree 8, two edges under each of four
  predicates. Objects are skewed toward node 0, the hot object (index
  `⌊nodes·u³⌋`), which ends up with 919 incoming edges at 10⁴
  assertions, 4,383 at 10⁵ and 20,422 at 10⁶. Each query runs through
  `id_core::graph::query::run` under a one-graph read policy.
- shapes: `point` `(x, _, ?o)`; `neighbourhood_2`
  `(x, _, ?m), (?m, _, ?n)`; `path` `(x, p0, ?a), (?a, p1, ?b),
(?b, p2, ?c)`; `hot_backlinks` `(?s, _, node0)`, first page.
- profiles: `initial` is `Profile::INITIAL` (100-row pages, 1,000-row
  ceiling, 1,000,000 index steps). `unbounded` is the same with no step
  budget, run up to 10⁵ assertions.
- `ID_BENCH_GQ_ASSERTIONS=10000,100000,1000000`,
  `ID_BENCH_GQ_QUERIES=40`, start nodes spread evenly across the nodes.
- oracle: at 10⁴ assertions every query's full result, paged to the
  end, equals a brute-force evaluation over the fixture (sorted
  multisets of projected nodes). 160 of 160 matched.

This is a CI-class host, not the reference laptop. The numbers give the
curve's shape on this host class; they are not latency commitments.

## The curve

Latency is p50 / p90 / p99 in ms under `initial`. Steps are the
engine's own `cost.scanned`, identical for every query of a shape.

| Assertions | Shape           |     Steps | Latency (ms)                       | Rows on page |
| ---------: | --------------- | --------: | ---------------------------------- | -----------: |
|        10⁴ | point           |    10,000 | 0.113 / 0.168 / 0.196              |            8 |
|        10⁴ | neighbourhood_2 |    90,000 | 3.085 / 3.241 / 5.958              |           64 |
|        10⁴ | path            |    70,000 | 2.916 / 3.012 / 3.044              |            8 |
|        10⁴ | hot_backlinks   |    10,000 | 0.432 / 0.448 / 0.507              |          100 |
|        10⁵ | point           |   100,000 | 3.250 / 4.839 / 5.674              |            8 |
|        10⁵ | neighbourhood_2 |   900,000 | 69.754 / 84.508 / 93.624           |           64 |
|        10⁵ | path            |   700,000 | 50.957 / 57.792 / 78.420           |            8 |
|        10⁵ | hot_backlinks   |   100,000 | 4.709 / 5.382 / 6.142              |          100 |
|        10⁶ | point           | 1,000,000 | 62.766 / 68.633 / 99.667           |            8 |
|        10⁶ | neighbourhood_2 |   refused | 40 of 40 refused at step 1,000,001 |            0 |
|        10⁶ | path            |   refused | 40 of 40 refused at step 1,000,001 |            0 |
|        10⁶ | hot_backlinks   | 1,000,000 | 68.514 / 73.090 / 93.803           |          100 |

The `unbounded` runs at 10⁴ and 10⁵ took the same steps and matched
the `initial` latencies within run-to-run noise (for example
neighbourhood_2 at 10⁵: 69.431 / 87.520 / 110.892 ms).

## What it shows

- **The cost is a full scan per pattern.** `run` scans every visible
  assertion once for each partial row of the previous pattern, so steps
  are N × (1 + rows carried between patterns): N for a point lookup,
  9N for two hops at out-degree 8, 7N for the three-step path. The
  result size barely matters (8 rows or 64) and nothing narrows the
  scan by subject.
- **Each step costs about 30 to 80 ns** on this host (3.25 ms for 10⁵
  point steps, 70 ms for 9 × 10⁵ two-hop steps), so latency tracks the
  step count.
- **The cliff is the step budget, at 10⁶ assertions.** Under the
  deployment profile every multi-pattern query is refused once the
  graph reaches about 1.1 × 10⁵ assertions for two hops (9N > 10⁶) and
  about 1.4 × 10⁵ for the path (7N > 10⁶). At 10⁶ assertions a single
  point lookup takes exactly the whole budget, and one more assertion
  in the graph would refuse that too. The refusal is clean (no partial
  rows), as designed.
- **The hot object is not a hot spot for reads yet**: a backlinks query
  costs N steps whatever the in-degree, because there is no index to
  make the cold case cheap. Its first page costs the same as a point
  lookup plus the extra matches.

## Not measured

- **Standing subscriptions** (the chapter's 100 live queries on the
  hot object): `main` has no live-query surface, so every line records
  `subscriptions=unsupported`.
- **10⁷ assertions**: not run. At the measured per-step cost, a point
  lookup would take about 10⁷ steps and be refused under the
  deployment profile.
- **A real degree distribution** from a production graph. The fixture
  fixes out-degree at 8 and skews only in-degree.

## Next

A subject index (and an object index for backlinks) would make a point
lookup cost its matches rather than N, and multi-pattern queries cost
the sum of their matches rather than N per partial row. That change
keeps the query language, the stable row order and the budget's
refusal semantics. The re-run oracle is this workload: the same rows
and digests, with steps falling from N-proportional to
result-proportional.
