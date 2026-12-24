# `mimalloc` v3.7.2 `MI_ENV_PREFIX` & Thread-Exit Audit for `id` Plugins (Starter Draft)

- **Slug**: `mimalloc-v372-env-prefix-and-thread-exit-audit-for-id-starter`
- **Category**: Allocator Upgrade & Multi-Instance DLL Isolation
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [`mimalloc` v3.7.2 (Nov 30, 2026 Refresh)](./mimalloc-v372-nov-2026-theap-exit-fixes-mi-env-prefix-and-swift-c23-abi-2026-refresh.md)
  - [Rust Global Allocator Benchmark: `mimalloc` v3 vs. `jemalloc` for `id` & `fleet`](./rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Updating `mimalloc` crates in `developing-today/code` to `v3.7.2` eliminates thread-exit `theap` UAF hazards (`#1518`) during Rust TLS/FLS teardown and unlocks `MI_ENV_PREFIX` isolation for native plugin DLLs.

## Open Questions & Prototype Plan

1. Verify when `libmimalloc-sys` / `mimalloc` Rust wrapper crates ship `v3.7.2` and expose `MI_ENV_PREFIX`.
2. Add a multi-thread teardown stress test verifying post-`mi_thread_done` allocations under ASan/TSan.
