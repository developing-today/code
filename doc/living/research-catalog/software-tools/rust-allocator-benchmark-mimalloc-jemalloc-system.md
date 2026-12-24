---
slug: rust-allocator-benchmark-mimalloc-jemalloc-system
title: "Rust Allocator Benchmark Plan: mimalloc v2 vs. v3.7.2 vs. tikv-jemallocator on id & fleet"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - mimalloc-v3-rust-benchmarks-security-2026.md
---

# Rust Allocator Benchmark Plan: `mimalloc v2` vs. `v3.7.2` vs. `tikv-jemallocator` on `id` & `fleet`

## Starter Summary

Following Fluree's November 2026 discovery that [`mimalloc v3.7.0`](mimalloc-v3-rust-benchmarks-security-2026.md) gained +21–28% on concurrent write-soak reads while regressing read-only BSBM by 10–19%, we need a repeatable local benchmark harness comparing `system`, `tikv-jemallocator`, `mimalloc v2`, and `rustfs-mimalloc` (`v3.7.2+`) on our own Rust workloads.

## Key Questions for `r2` Promotion

1. **RSS vs. Tail Latency**: Measure p99 latency and steady-state RSS under `MIMALLOC_ARENA_PURGE_MULT` tuning on NixOS/Threadripper and small cloud VMs.
2. **Dynamic Library Safety**: Verify zero TLS conflicts when building `cdylib` / Python / Android `.so` artifacts.

## Primary Citations

- [Fluree Labs — mimalloc v3 Evaluation (Nov 2026)](https://labs.flur.ee/docs/db/design/mimalloc-v3-evaluation)
