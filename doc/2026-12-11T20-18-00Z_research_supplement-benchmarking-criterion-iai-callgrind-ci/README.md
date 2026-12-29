# Research Supplement: Statistical vs. Instruction-Count Benchmarking in CI (Track I: I37-I39)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track I (I37 statistical microbenchmarking with Criterion.rs bootstrap confidence intervals and outlier detection, I38 deterministic instruction-count benchmarking with iai-callgrind on noisy shared CI runners, I39 end-to-end macrobenchmark harnesses and preventing microbenchmark overfitting)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Performance regressions in ID's parser, query engine, storage journal, or wire codecs are easy to introduce accidentally, yet running wall-clock microbenchmarks on shared cloud CI runners produces 5-25% jitter from noisy neighbors, CPU frequency scaling, and thermal throttling:

1. When is Criterion.rs the right tool, and how do its warmup, bootstrap resampling, and `black_box` guards avoid measurement illusions?
2. How does `iai-callgrind` achieve near-zero-noise regression detection on shared CI VMs using Valgrind Callgrind's simulated CPU and cache counters?
3. Why must microbenchmarks be paired with end-to-end macrobenchmarks so optimizations do not overfit synthetic hot loops?

## 2. Primary Source Findings

### 2.1 Criterion.rs Statistical Microbenchmarking (I37)

Criterion.rs executes each benchmark through an explicit warmup phase, collects many timed samples, and uses non-parametric bootstrap resampling with Mann-Whitney U / t-test significance checks to report confidence intervals and classify outliers (see [The Criterion.rs User Guide](https://bheisler.github.io/criterion.rs/book/) and [Criterion.rs Repository](https://github.com/bheisler/criterion.rs)).

- **Dead-code elimination pitfalls**: Always wrap inputs and outputs in `std::hint::black_box` so LLVM cannot constant-fold the benchmarked call away.
- **Where Criterion shines**: Local engineering iteration on dedicated hardware (with CPU governor pinned), measuring real wall-clock effects such as branch misprediction, memory bandwidth, concurrency contention, and kernel syscalls that instruction simulators cannot model accurately.

### 2.2 `iai-callgrind` Deterministic CI Benchmarking (I38)

`iai-callgrind` runs Rust benchmarks under Valgrind's Callgrind tool, recording exact CPU instruction counts, L1/LL cache read/write hits and misses, RAM accesses, and estimated cycles (see [iai-callgrind Repository](https://github.com/iai-callgrind/iai-callgrind) and [Valgrind Callgrind Manual](https://valgrind.org/docs/manual/cl-manual.html)).

- **Noise immunity**: Because Callgrind counts executed instructions deterministically in a simulated cache hierarchy rather than reading wall-clock timers, a 1-2% algorithmic regression is reliably reproducible even on oversubscribed GitHub Actions runners.
- **Limitations**: Callgrind runs ~10-50x slower than native execution and does not model out-of-order superscalar execution, true multi-core lock contention, or disk/network I/O latency. Keep `iai-callgrind` benchmarks small, single-threaded, and focused on pure CPU/allocation hot paths (parsers, codecs, query planners, CRDT merges).

### 2.3 Macrobenchmarks and Regression Discipline (I39)

The Rust Performance Book stresses benchmarking realistic workloads end-to-end alongside microbenchmarks, because optimizing a microbenchmark in isolation can worsen instruction-cache pressure, allocator fragmentation, or serialization overhead in the full binary (see [The Rust Performance Book: Benchmarking](https://nnethercote.github.io/perf-book/benchmarking.html)).

- **Tiered CI strategy**: Run fast `iai-callgrind` instruction-count checks on PRs for core library hot paths (flagging regressions >2-3%), and run native Criterion + end-to-end macrobenchmarks (e.g., full journal replay, query fanout, workspace sync) on scheduled nightly jobs on a dedicated bare-metal or pinned-CPU runner.

## 3. Design Implications for ID

| Benchmark Tier                 | Tooling                                                | Target Signal & Cadence                                                      |
| :----------------------------- | :----------------------------------------------------- | :--------------------------------------------------------------------------- |
| PR regression gate (CPU/alloc) | `iai-callgrind` on Linux CI                            | Exact instructions, L1/LL cache misses, heap allocs; alert on >2% regression |
| Local micro-optimization       | `criterion.rs` (`cargo bench`)                         | Real wall-clock throughput and variance on developer hardware                |
| End-to-end macrobenchmarks     | Dedicated harness (journal replay, sync, HTTP/WS load) | p50/p95/p99 latency and peak RSS on nightly/release runners                  |
| Hygiene guardrail              | `std::hint::black_box` + fixed seeds                   | Eliminates dead-code folding and random-input drift across commits           |

## 4. Open Questions and Follow-Up Hooks

- Which 5 core pure-Rust functions in `pkgs/id` (e.g., store lookup, blob framing, document parsing, tag indexing) should form the initial `iai-callgrind` PR suite?
- Should PR benchmark reports post a compact diff table comment only when a threshold is breached, to avoid noisy bot comments on every PR?

## 5. Primary Sources

1. [The Criterion.rs User Guide](https://bheisler.github.io/criterion.rs/book/)
2. [Criterion.rs Repository](https://github.com/bheisler/criterion.rs)
3. [iai-callgrind Repository](https://github.com/iai-callgrind/iai-callgrind)
4. [Valgrind Callgrind Manual](https://valgrind.org/docs/manual/cl-manual.html)
5. [The Rust Performance Book: Benchmarking](https://nnethercote.github.io/perf-book/benchmarking.html)
   | Benchmark Tier | Tooling | Target Signal & Cadence |
   | :--- | :--- | :--- |
   | PR regression gate (CPU/alloc) | `iai-callgrind` on Linux CI | Exact instructions, L1/LL cache misses, heap allocs; alert on >2% regression |
   | Local micro-optimization | `criterion.rs` (`cargo bench`) | Real wall-clock throughput and variance on developer hardware |
   | End-to-end macrobenchmarks | Dedicated harness (journal replay, sync, HTTP/WS load) | p50/p95/p99 latency and peak RSS on nightly/release runners |
   | Hygiene guardrail | `std::hint::black_box` + fixed seeds | Eliminates dead-code folding and random-input drift across commits |
