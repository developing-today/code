# Matched comparison for actor and target reads

Run `node super/measure-native-paired.mjs > paired.json` from pkgs/id-explorer on Node 24. Use `--smoke` for wiring only. To make a release job fail on a non-passing result add `--guard covering` or `--guard candidate`. Without that flag JSON contains both decisions and any correctness failure still fails the process.

## Data and comparison

Use one fresh primary, production graphResponse publications, WAL with synchronous FULL, FTS triggers, the real preview-v1 exporter, 16,384 seeded events and 8,192 concurrent appends in groups of 32. Synthetic identity and admission, local storage, warm connections and read projection boundaries match the durable benchmark. Data generation and all checks run in-process. The reader interval ends at the seed, even during appends. Independent checks cover actor, sequence, text, target, lookahead and exclusive scan progress. The isolated reader runs 600 measured cycles. Two competing readers run while the writer is active, so counts vary. Closed-loop claims exclude external service delays and cold starts.

Each cycle pairs one viewer, normalized target, direction, cursor and result size across three SQL designs on the same connection. The Worker readFeed function runs for each request. The adapter supplies prebound SQL alternatives for the same validated request, keeping preparation and SQL generation outside the comparison. This measures execution and hydration rather than D1 or the network. The frozen baseline comes from ba4024aedd65. Candidate uses an actor index boundary seek and primary row probes. Covering uses the same boundary but lets SQLite probe the target and sequence index on both live and sealed events. Confirm the chosen plan before attributing a difference to the index. The hot actor control has no target and executes identical SQL three ways.

Within a block the six calls follow ABC CBA. Rotate through all six permutations of A, B and C. Each pair therefore runs ABBA or BAAB on the same request, balancing first-call advantages. Calls have separate timings including the same production digest checks on ordinary rows. The next reader starts with a different permutation and cursor. A warmup of 24 unmeasured cycles precedes the start barrier. Read and write checks abort on discrepancies.

## Guard

Report p50, p95 and p99, maximum and counts exceeding 1 or 10 ms. A positive delta means the tested design took longer than baseline. For p95 and p99 resample contiguous blocks of 12 cycles with replacement, preserving the matched request observations for all designs. Each reader contributes its own blocks. Compute 500 deterministic bootstrap differences and the central 95% interval. This is a screening tool for observed differences. Serial dependence, repeated requests, many comparisons and few p99 outliers can make confidence intervals unstable. Inspect the identical-SQL controls and repeat suspicious results on the same runner class.

- Any target workload with a positive lower endpoint and positive point difference triggers regression.
- An uncertain increase above both 10% and 0.02 ms at p95 or both 20% and 0.10 ms at p99 triggers recheck. Keep the existing plan pending another run.
- Smaller uncertain increases are recorded as drift. Increases in the identical SQL control are listed separately.
- A smoke run or fewer than 500 observations per design in either load mode is insufficient. Neither condition can pass the guard.
- Pass means no detected or large unresolved regression in these reverse-read cases. Check forward semantic equivalence in actor-window and activity tests separately. A pass alone does not establish a speedup or justify deployment.
