# Research Supplement: Continuous Profiling, Flamegraphs, and Tail-Latency Diagnostics in Rust (Track I: I31-I33)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track I (I31 sampling CPU profiling and flamegraphs with pprof-rs, I32 HdrHistogram high-dynamic-range tail latency and coordinated omission, I33 Rust heap allocation profiling with dhat-rs for long-lived daemons)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Tracing spans show _which_ request was slow, but diagnosing why a Rust daemon burns CPU, leaks heap memory over weeks, or exhibits p999 latency spikes requires continuous low-overhead profiling and accurate latency histograms:

1. How do sampling CPU profilers and flamegraphs expose hot code paths in production Rust services with negligible overhead?
2. Why do naive percentile averages and closed-loop benchmarks hide real p99/p999 stalls (coordinated omission), and how does HdrHistogram solve recording accuracy across microsecond-to-second ranges?
3. How can `dhat-rs` and allocator profiling catch transient allocation churn and slow memory growth in CI and staging?

## 2. Primary Source Findings

### 2.1 Sampling CPU Profiling and Flamegraphs (I31)

Flamegraphs visualize aggregated stack samples horizontally by inclusive CPU share and vertically by call depth, making wide plateaus of unexpected CPU work immediately obvious (see [Brendan Gregg: Flame Graphs](https://www.brendangregg.com/flamegraphs.html)).

- **In-process Rust sampling**: `pprof-rs` uses POSIX `SIGPROF` timers and backtrace unwinding inside a Rust binary to emit SVG flamegraphs or `pprof` protobuf profiles on demand (for example, behind a localhost admin endpoint) with roughly 1% overhead during active sampling windows (see [tikv/pprof-rs Repository](https://github.com/tikv/pprof-rs)).
- **Frame pointers in release builds**: Compiling release binaries with `force-frame-pointers=yes` and debug symbols (or split DWARF) preserves fast, accurate stack unwinding for both `pprof-rs` and external Linux `perf`/eBPF profilers.

### 2.2 HdrHistogram and Coordinated Omission (I32)

HdrHistogram maintains fixed-precision bucketed latency counts across a wide dynamic range (e.g., 1 microsecond to 1 hour at 3 significant digits) with bounded memory footprint and O(1) recording (see [HdrHistogram Project](https://hdrhistogram.org/) and [hdrhistogram Crate Documentation](https://docs.rs/hdrhistogram/latest/hdrhistogram/)).

- **Coordinated omission**: When a benchmark generator waits for one request to finish before sending the next, a 2-second GC or lock stall records only _one_ slow sample instead of all requests that would have queued behind the stall in production. Recording expected-vs-actual service time (`record_correcting_for_coordinated_omission`) or driving open-loop arrival rates exposes true user-visible tail latency.

### 2.3 Heap and Allocation Churn Profiling (I33)

Long-lived Rust daemons rarely suffer classic use-after-free bugs, but they frequently suffer unbounded cache growth, `Arc` cycles, or excessive short-lived `Vec`/`String` allocation churn under load.

- **Exact allocation attribution**: `dhat-rs` wraps Rust's global allocator in test or profiling builds to record total bytes allocated, peak live heap, and end-of-run retained blocks per call stack, and even supports unit-test assertions on exact heap allocation budgets (see [dhat Crate Documentation](https://docs.rs/dhat/latest/dhat/)).

## 3. Comparative Summary

| Diagnostic Tool          | Overhead                      | Primary Signal                                          | Best Environment                              |
| ------------------------ | ----------------------------- | ------------------------------------------------------- | --------------------------------------------- |
| `pprof-rs` / Flamegraphs | ~1% when sampling             | Hot CPU call stacks                                     | On-demand production / staging admin endpoint |
| `hdrhistogram`           | O(1) ns per sample            | Accurate p50/p99/p999 + coordinated-omission correction | Production metrics and open-loop load tests   |
| `dhat-rs`                | High (instrumented allocator) | Allocation churn, peak live heap, exact test budgets    | CI regression tests and staging soak runs     |

## 4. Design Takeaways for ID

1. **Preserve unwind metadata in release profiles**: Enable frame pointers and split debug info in ID release builds so production CPU flamegraphs resolve cleanly without rebuilding.
2. **Use HdrHistogram with open-loop load generators**: Measure sync, query, and relay latency using HdrHistogram with coordinated-omission accounting so lock contention and fsync stalls are never masked by closed-loop test harnesses.
3. **Gate hot-path allocation budgets in CI**: Add targeted `dhat-rs` allocation-count tests on hot serialization, framing, and index-lookup paths to catch accidental per-message heap allocations before release.

## 5. References

1. [Brendan Gregg: Flame Graphs](https://www.brendangregg.com/flamegraphs.html)
2. [tikv/pprof-rs Repository](https://github.com/tikv/pprof-rs)
3. [HdrHistogram: High Dynamic Range Histogram](https://hdrhistogram.org/)
4. [hdrhistogram Crate Documentation](https://docs.rs/hdrhistogram/latest/hdrhistogram/)
5. [dhat Crate Documentation](https://docs.rs/dhat/latest/dhat/)
   Tracing spans show _which_ request was slow, but diagnosing why a Rust daemon burns CPU, leaks heap memory over weeks, or exhibits p999 latency spikes requires continuous low-overhead profiling and accurate latency histograms:

- **Coordinated omission**: When a benchmark generator waits for one request to finish before sending the next, a 2-second GC or lock stall records only _one_ slow sample instead of all requests that would have queued behind the stall in production. Recording expected-vs-actual service time (`record_correcting_for_coordinated_omission`) or driving open-loop arrival rates exposes true user-visible tail latency.
  | Diagnostic Tool | Overhead | Primary Signal | Best Environment |
  | --- | --- | --- | --- |
  | `pprof-rs` / Flamegraphs | ~1% when sampling | Hot CPU call stacks | On-demand production / staging admin endpoint |
  | `hdrhistogram` | O(1) ns per sample | Accurate p50/p99/p999 + coordinated-omission correction | Production metrics and open-loop load tests |
  | `dhat-rs` | High (instrumented allocator) | Allocation churn, peak live heap, exact test budgets | CI regression tests and staging soak runs |
