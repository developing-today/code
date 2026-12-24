# Matched comparison for actor and target reads

Run `node super/measure-native-paired.mjs > paired.json` from `pkgs/id-explorer` on Node 24. Supported CLI flags are `--smoke`, `--no-fts`, and `--guard covering|candidate`. Use `--smoke` for wiring only (reduces `seed` to 2,048, `append` to 256, `warmup` to 2, isolated `fixed` cycles to 8, and bootstrap `trials` to 20). Pass `--no-fts` to disable FTS trigger installation on the primary database. Each `report.gate[label]` evaluates to `'insufficient'`, `'regression'`, `'recheck'`, or `'pass'`; adding `--guard covering` or `--guard candidate` sets `process.exitCode = 1` whenever `report.gate[label] !== 'pass'`. Without `--guard`, JSON contains both decisions and any correctness failure still fails the process.

## Data and comparison

Use one fresh primary (`journal_mode=WAL`, `synchronous=FULL`, `cache_size=-65536`, `busy_timeout=5000`, `wal_autocheckpoint=4096`) and read-only reader connections (`timeout: 5000`, `busy_timeout=5000`, `query_only=ON`, `cache_size=-16384`), production graphResponse publications, FTS triggers (unless `--no-fts` is set), the real preview-v1 exporter, 16,384 seeded events and 8,192 concurrent appends in groups of 32. Synthetic identity and admission, local storage, warm connections and read projection boundaries match the durable benchmark. Data generation and all checks run in-process. The reader interval ends at the seed, even during appends. Independent checks cover actor, sequence, text, target, lookahead and exclusive scan progress. The isolated reader runs 600 measured cycles. Two competing readers run while the writer is active, so counts vary. Closed-loop claims exclude external service delays and cold starts.

Each cycle pairs one viewer, normalized target, direction, cursor and result size across three SQL designs on the same connection. The Worker readFeed function runs for each request. The adapter supplies prebound SQL alternatives for the same validated request, keeping preparation and SQL generation outside the comparison. This measures execution and hydration rather than D1 or the network. The frozen baseline comes from ba4024aedd65. Candidate uses an actor index boundary seek and primary row probes. Covering uses the same boundary but lets SQLite probe the target and sequence index on both live and sealed events. Confirm the chosen plan before attributing a difference to the index. The hot actor control has no target and executes identical SQL three ways.

Within a block the six calls follow ABC CBA. Rotate through all six permutations of A, B and C. Each pair therefore runs ABBA or BAAB on the same request, balancing first-call advantages. Calls have separate timings including the same production digest checks on ordinary rows. The next reader starts with a different permutation and cursor. A warmup of 24 unmeasured cycles precedes the start barrier. Read and write checks abort on discrepancies.

## Guard

Report p50, p95 and p99, maximum and counts exceeding 1 or 10 ms. A positive delta means the tested design took longer than baseline. For p95 and p99 resample contiguous blocks of 12 cycles with replacement, preserving the matched request observations for all designs. Each reader contributes its own blocks. Compute 500 deterministic bootstrap differences and the central 95% interval. This is a screening tool for observed differences. Serial dependence, repeated requests, many comparisons and few p99 outliers can make confidence intervals unstable. Inspect the identical-SQL controls and repeat suspicious results on the same runner class.

- Any target workload with a positive lower endpoint and positive point difference triggers regression.
- An uncertain increase above both 10% and 0.02 ms at p95 or both 20% and 0.10 ms at p99 triggers recheck. Keep the existing plan pending another run.
- Smaller uncertain increases are recorded as drift. Increases in the identical SQL control are listed separately.
- A smoke run or fewer than 500 observations per design in either load mode is insufficient. Neither condition can pass the guard.
- Pass means no detected or large unresolved regression in these reverse-read cases. Check forward semantic equivalence in actor-window and activity tests separately. A pass alone does not establish a speedup or justify deployment.

## Decision on December 18, 2026

Keep the existing 257-key seek and 256-key page budget. The [matched trial](https://github.com/developing-today-forks/fleet/actions/runs/50311136082) on 71f429c4 compared all three plans on the same runner with 1,200 isolated and 5,388 contended observations per design per workload. [Full results](../../../doc/super/paired.json) include query plans and intervals.

| Read with concurrent appends | Baseline p95 ms | Boundary p95 ms | Covering p95 ms |
| ---------------------------- | --------------: | --------------: | --------------: |
| Primary dense                |          0.8753 |          0.8317 |          0.8767 |
| Primary sparse               |          0.3309 |          0.3177 |          0.3476 |
| Sealed sparse                |          0.2401 |          0.2592 |          0.2529 |
| Sealed absent                |          0.2069 |          0.2268 |          0.2149 |

Both alternatives failed the regression guard. The first improved live dense reads but lost on sealed sparse and absent targets. The identical-SQL control also drifted. Repeat before attributing small changes to the plan. For #27763 try routing only primary reads to the boundary design, then separate hydration costs from index work. Aim for a further tenfold reduction in the slowest local p95 while checking p99 and write cost. Measure hosted latency independently.
