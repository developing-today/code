# Starter Draft: `snmalloc 0.7.6` GWP-ASan & 16 KB Page Allocator Eval for `id` and `fleet`

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b050`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [`snmalloc` `0.7.0`–`0.7.6` & `snmalloc-rs` Deep Dive](./snmalloc-070-to-076-and-snmalloc-rs-2025-2026-message-passing-allocator-pac-hardening-gwp-asan-and-vs-mimalloc-jemalloc-2026.md)

## Goal

Benchmark `snmalloc-rs 0.7.6` against `mimalloc v3` and `jemalloc` on multi-threaded `id` / `fleet` workloads and evaluate its secondary-allocator GWP-ASan hook for canary daemons.

## Next Steps

1. Add an optional `--features alloc-snmalloc` Cargo feature pinning `snmalloc-rs >= 0.7.6` (avoiding the `0.7.0` wake-on-address bug) alongside existing [allocator benchmarks](./rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet.md).
2. Compare RSS, p99 latency, and cross-thread deallocation throughput on Tokio/NATS/Iroh workloads.
3. Prototype `snmalloc`'s GWP-ASan secondary allocator mode on a staging `fleet` daemon to test probabilistic FFI/unsafe bug detection at production CPU budgets.
