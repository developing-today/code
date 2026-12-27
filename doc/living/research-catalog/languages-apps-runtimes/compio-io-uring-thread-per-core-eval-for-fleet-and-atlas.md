---
slug: compio-io-uring-thread-per-core-eval-for-fleet-and-atlas
title: "Evaluating compio Thread-per-Core io_uring for fsync-Heavy Fleet & Atlas Storage Engines"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md
---

# Evaluating `compio` Thread-per-Core `io_uring` for `fsync`-Heavy `Fleet` & `Atlas` Storage Engines

## Starter Summary

Applies [Apache Iggy's `compio` + `io_uring` thread-per-core migration (`92%` P9999 drop, `+18%` `fsync` throughput) and `HttpArena`'s `Tokio` HTTP advantage](rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md) to `Fleet` and `Atlas`.

## Key Questions for `r2` Promotion

1. **Workload Split**: Isolate `compio` to append-only `fsync` storage/log partitions while keeping standard `axum`/`tonic` control planes on `Tokio`.
2. **Kernel & Container Policy**: Verify `io_uring` seccomp/Talos Linux kernel support on the Threadripper homelab cluster.

## Primary Citations

- [RobustMQ Blog — Apache Iggy's Migration to `compio` (Mar 28, 2026)](https://robustmq.com/en/Blogs/57)
