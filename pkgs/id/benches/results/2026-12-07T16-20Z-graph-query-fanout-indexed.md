# Graph query cost with term indexes (#18847 cliff 2, after the fix)

- attempted: 2026-12-07, one dispatch
- run (org-run, Blacksmith runner, 4 vCPU):
  [47851770647](https://github.com/developing-today/code/actions/runs/47851770647)
  (branch head `a660f6c2c`)
- build: `cargo bench` profile (optimized)
- command: `cd pkgs/id && cargo bench --bench world_bench -- --only graph_query_fanout`
  (default sizes and query count, same workload as
  [the first measurement](2026-12-07T13-30Z-graph-query-fanout-cliff2.md))
- change under test: `Snapshot` keeps subject, predicate and object
  indexes by graph, and each pattern reads the shortest candidate list
  its known terms name (full scan of the readable graphs only when no
  term is known).

## Results (`Profile::INITIAL`, 40 queries per row)

| Assertions | Shape           | Steps  | p50      | p99      | Refused | Before (steps, p50) |
| ---------- | --------------- | ------ | -------- | -------- | ------- | ------------------- |
| 10⁴        | point           | 8      | 0.003 ms | 0.022 ms | 0       | 10⁴, 0.113 ms       |
| 10⁵        | point           | 8      | 0.003 ms | 0.020 ms | 0       | 10⁵, 3.25 ms        |
| 10⁶        | point           | 8      | 0.004 ms | 0.019 ms | 0       | 10⁶, 62.8 ms        |
| 10⁵        | neighbourhood_2 | 72     | 0.036 ms | 0.066 ms | 0       | 9×10⁵, 69.8 ms      |
| 10⁶        | neighbourhood_2 | 72     | 0.056 ms | 0.072 ms | 0       | refused 40/40       |
| 10⁵        | path            | 56     | 0.017 ms | 0.046 ms | 0       | 7×10⁵, 51 ms        |
| 10⁶        | path            | 56     | 0.029 ms | 0.052 ms | 0       | refused 40/40       |
| 10⁴        | hot_backlinks   | 919    | 0.143 ms | 0.619 ms | 0       | 10⁴, 0.432 ms       |
| 10⁵        | hot_backlinks   | 4,383  | 0.498 ms | 3.05 ms  | 0       | 10⁵, 4.71 ms        |
| 10⁶        | hot_backlinks   | 20,422 | 19.2 ms  | 28.0 ms  | 0       | 10⁶, 68.5 ms        |

The brute-force oracle matched 160 of 160 queries at 10⁴ (40 per shape,
unbounded profile).

## Findings

- Cost now follows the matches. A point lookup takes 8 steps (the
  node's out-degree) at every size, two hops 72 and the path 56. Nothing
  is refused at 10⁶ assertions, where the scan refused every two-hop
  and path query.
- The remaining growth is `hot_backlinks`: its steps equal the hot
  object's in-degree (20,422 at 10⁶), because a page evaluates every
  row before it takes the first 100. At about 1 µs per step it is
  19 ms p50, well inside the budget, but a hot object with more than
  10⁶ backlinks would hit the step budget for a 100-row page. Stopping
  evaluation once a page plus one row is in hand would bound it by the
  page size.
- Building the indexes is part of `Snapshot::new` (fixture 2.45 s at
  10⁶, including generation).

## Follow-up: the page stops once it knows more rows follow

- run: [47856628788](https://github.com/developing-today/code/actions/runs/47856628788)
  (branch head `8ad5fabe8`), same command and runner
- change under test: the last pattern stops extending once it holds the
  rows through the page's end plus one.

| Assertions | hot_backlinks steps | p50                    | p99      |
| ---------- | ------------------- | ---------------------- | -------- |
| 10⁴        | 101 (was 919)       | 0.012 ms               | 0.022 ms |
| 10⁵        | 101 (was 4,383)     | 0.011 ms               | 0.067 ms |
| 10⁶        | 101 (was 20,422)    | 0.015 ms (was 19.2 ms) | 0.086 ms |

Point, two-hop and path steps are unchanged (their results fit one
page). The oracle again matched every query at 10⁴. A deep page still
costs its offset, since a resume re-evaluates the rows before it.
