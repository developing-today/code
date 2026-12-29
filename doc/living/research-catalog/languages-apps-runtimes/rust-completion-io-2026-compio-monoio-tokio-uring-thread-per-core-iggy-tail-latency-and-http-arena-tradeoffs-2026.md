---
slug: rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026
title: "Completion-Based Async I/O in Rust (2025–2026): compio, monoio, tokio-uring & Glommio — Apache Iggy's 92% P9999 Tail-Latency Drop vs. HttpArena epoll Trade-Offs"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - compio-io-uring-thread-per-core-eval-for-fleet-and-atlas.md
  - rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md
---

# Completion-Based Async I/O in Rust (2025–2026): `compio`, `monoio`, `tokio-uring` & `Glommio` — Apache Iggy's `92%` P9999 Tail-Latency Drop vs. `HttpArena` `epoll` Trade-Offs

## Summary

For disk-heavy and high-concurrency Rust servers, **completion-based I/O (`io_uring` on Linux, `IOCP` on Windows)** paired with **shared-nothing thread-per-core** scheduling dramatically reduces tail latency compared to `Tokio`'s work-stealing `epoll` model. In **Apache Iggy's 2024–2026 production migration** (`tokio` -> `monoio` PoC -> `Glommio` stalled -> **`compio`**), pinning threads to physical cores with zero locks cut **P9999 latency up to `92%`** (`86.30 ms -> 7.17 ms`) and boosted `fsync` storage throughput **`+18%`**. Crucially, however, `monoio` and **`HttpArena` (Dec 19, 2026)** benchmarks prove `epoll`/`Tokio` still wins on low-connection-count or pure stateless HTTP/1.1 workloads.

## Architecture & Runtime Landscape (2026)

- **Why `io_uring` + `compio` Differs from `Tokio`**:
  - Readiness-based `epoll` requires blocking thread pools for disk `fsync` and incurs cross-core work-stealing lock/cache-line bounce.
  - **`compio`** submits owned buffers directly to Linux `io_uring` submission queues (and Windows `IOCP`), completing disk and network ops asynchronously on a **shared-nothing thread pinned to a physical CPU core** via consistent hashing of connections and partitions.
- **Apache Iggy Post-Migration Benchmarks (`robustmq.com`, Mar 28, 2026)**:

| Scenario                    | Metric           | `Tokio`                 | `compio` / `io_uring`  | Improvement    |
| :-------------------------- | :--------------- | :---------------------- | :--------------------- | :------------- |
| `8 producers x 8 streams`   | P999 / P9999     | `2.36 ms` / `34.00 ms`  | `1.81 ms` / `6.51 ms`  | `23%` / `81%`  |
| `16 producers x 16 streams` | P99 / P9999      | `3.01 ms` / `86.30 ms`  | `2.05 ms` / `7.17 ms`  | `32%` / `92%`  |
| `32 producers x 32 streams` | P95 / P99        | `3.77 ms` / `4.52 ms`   | `1.62 ms` / `1.82 ms`  | `57%` / `60%`  |
| `16 partitions + fsync`     | Throughput / P95 | `843 MB/s` / `18.00 ms` | `992 MB/s` / `9.98 ms` | `+18%` / `45%` |

- **Where `Tokio` (`epoll`) Still Wins**:
  - `monoio`'s own benchmarks document that on a **single core with few connections**, `Tokio` has lower latency and higher throughput than `io_uring`.
  - On **`HttpArena` (Dec 19, 2026)** HTTP/1.1 benchmarks, `tokio` (composite `3612`) beat `tokio-uring` (`2545`, `3.57M req/s` baseline, `175 MiB`) by **`+42%`**, confirming `io_uring`'s largest payoff is **disk `fsync` + multi-core lock-free partitioning**, not simple request/response HTTP.

## Design Trade-Offs & Failure Modes

- **Owned-Buffer & `!Send` Ecosystem Split**: Completion-based runtimes require transferring buffer ownership to the kernel (`BufResult`), making standard `tokio::io::AsyncRead` / `hyper` / `axum` libraries non-drop-in without adapter layers.
- **Maintenance Risk**: Apache Iggy explicitly passed on `Glommio` because upstream maintenance had stalled, selecting `compio` for active maintenance plus cross-platform `IOCP` support.

## Concrete Relevance to `developing-today/code`

- **`Fleet` & `Atlas` Storage Daemons**: Evaluate **[`compio` thread-per-core `io_uring` strictly for `fsync`-heavy `Atlas`/`Fleet` storage engines while keeping standard HTTP/control planes on `Tokio`](compio-io-uring-thread-per-core-eval-for-fleet-and-atlas.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Apache Iggy's 4-phase runtime selection (`tokio` -> `monoio` -> `Glommio` stalled -> `compio` `io_uring`/`IOCP`), all post-migration latency/throughput figures (`23%`–`92%` tail latency, `843 -> 992 MB/s` `fsync`), `monoio` single-core low-connection `epoll` advantage, and `HttpArena` Dec 19, 2026 `tokio` (`3612`) vs. `tokio-uring` (`2545`, `+42%`, `3,565,878 req/s`) figures are verified directly from `robustmq.com/en/Blogs/57`, `github.com/bytedance/monoio`, and `http-arena.com/frameworks/tokio-uring/`.

## Primary Citations

- [RobustMQ Blog — Tokio Scheduling Jitter & `io_uring`: Apache Iggy's Migration to `compio` (Mar 28, 2026)](https://robustmq.com/en/Blogs/57)
- [HttpArena — `tokio-uring` vs. `tokio` HTTP/1.1 Benchmark & Ranking (Dec 19, 2026)](https://http-arena.com/frameworks/tokio-uring/)
- [GitHub — `bytedance/monoio` `benchmark.md` (`io_uring` vs. `epoll` Scaling Thresholds)](https://github.com/bytedance/monoio/blob/master/docs/en/benchmark.md)
