# Starter Draft: `compio v0.20` (`io-compat-tokio`) & Thread-Per-Core Tail-Latency Eval for `fleet`

- **Slug**: `compio-v020-tokio-compat-and-thread-per-core-fleet-eval-starter`
- **Category**: Rust Async Runtimes & Performance Engineering
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [Rust `io_uring` `compio` vs. `monoio` & `tokio` (Late 2026)](./rust-io-uring-compio-vs-monoio-and-tokio-late-2026.md)
- **Tracking**: `Refs #20785`

## Scope & Action Plan

1. **Targeted Benchmark**: Benchmark `compio v0.20` (`io_uring` + `SQPOLL` + `io-compat-tokio` + `compio-quic` UDP GSO/GRO) vs. `tokio` on a `fleet` `fsync`-heavy log/relay microbenchmark measuring P95/P99/P9999 latency.
2. **Decision Gate**: Adopt `compio` only for data-plane binaries where tail-latency wins outweigh thread-per-core `!Send` sharding complexity; keep control-plane services on `tokio`.
