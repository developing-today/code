---
slug: rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet
title: "Benchmarking jemalloc vs. mimalloc v3 (mimalloc-pprof) for id & Fleet Daemons"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md
---

# Benchmarking `jemalloc` vs. `mimalloc v3` (`mimalloc-pprof`) for `id` & `Fleet` Daemons

## Starter Summary

Applies [Meta's March 2026 `jemalloc` unarchival and `mimalloc v3` / `mimalloc-pprof`](rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md) to `id` CLI/desktop binaries and long-lived Linux `Fleet` services.

## Key Questions for `r2` Promotion

1. **Steady-State RSS & Bursts**: Compare 24-hour RSS stability and p99 latency under bursty `tokio` traffic on Linux x86_64.
2. **Heap Profiling**: Validate `MIMALLOC_PROF=1` `512 KiB` `pprof` dumps vs. `jemalloc` `jeprof`.

## Primary Citations

- [Meta Engineering — Renewed Commitment to `jemalloc`](https://engineering.fb.com/2026/03/02/data-infrastructure/investing-in-infrastructure-metas-renewed-commitment-to-jemalloc/)
