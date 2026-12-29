# Research Supplement: PostgreSQL `pgbench` -- Benchmarking and Custom Workloads

- **Track / Cells**: Track H (`H430`-`H432`)
- **Batch**: `21513-b326`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [PostgreSQL Documentation: pgbench](https://www.postgresql.org/docs/current/pgbench.html)

## 1. Purpose and Workload Modes

`pgbench` is PostgreSQL's built-in benchmarking client for measuring transaction throughput (TPS) and latency under concurrent database load. It supports:

- **Default built-in TPC-B-like workload**: Initializes standard benchmark tables (`pgbench_accounts`, `pgbench_branches`, `pgbench_tellers`, `pgbench_history`) at a configurable scale factor and executes repeated multi-statement transactions.
- **Custom benchmark scripts**: Replaces the default transaction script with user-supplied SQL workload files so operators can benchmark application-specific query mixes and schemas.

## 2. Concurrency, Rate Limiting, and Failure Tracking

`pgbench` provides fine-grained controls for modeling steady-state production traffic rather than only unbounded saturation runs:

- **Concurrency & Duration**: `--client=<N>` (`-c`) sets simulated concurrent database sessions; `--time=<sec>` (`-T`) bounds total run length (alternative to fixed transaction counts).
- **Rate Throttling (`--rate=<tps>`)**: Targets a specified transaction rate (Poisson-distributed arrival schedule) to measure latency at controlled load levels without saturating the server.
- **Latency Limits (`--latency-limit=<ms>`)**: Marks transactions exceeding the latency threshold as late/skipped to expose tail-latency SLO violations.
- **Aggregated Logging (`--log --aggregate-interval=<sec>`)**: Emits periodic aggregated transaction counts and latency statistics instead of unbounded per-transaction log lines.
- **Retries & Detailed Failure Reporting (`--max-tries=<N>`, `--failures-detailed`)**: Retries serialization or deadlock failures up to `N` attempts and breaks down failure causes in the final report.

Example command from the PostgreSQL documentation:

```sh
pgbench --aggregate-interval=10 --time=20 --client=10 --log --rate=1000 --latency-limit=10 --failures-detailed --max-tries=10 test
```

## 3. Benchmarking Hygiene

1. **Separate Saturation vs. Throttled Runs**: Use unbounded runs to find peak throughput and `--rate` + `--latency-limit` runs to measure tail latency at target production QPS.
2. **Enable `--failures-detailed` on Contended Workloads**: Explicitly track serialization/deadlock retries via `--max-tries` and `--failures-detailed` so retried transactions are not silently obscured.
3. **Use Aggregated Logs for Long Runs**: Pair `--log` with `--aggregate-interval` during multi-minute soak tests to keep disk I/O from perturbing client measurements.
