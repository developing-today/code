# Research Supplement: Memory Allocators, Arena Allocation, and Container RSS Control in Rust (Track D: D43-D45)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track D (D43 thread-local caching, size-class fragmentation, and RSS retention across glibc malloc, jemalloc, and mimalloc, D44 Rust GlobalAlloc ergonomics, bumpalo per-request arenas, and dhat-rs heap profiling, D45 preventing container OOM kills via arena limits, dirty-page decay tuning, and bounded memory pools)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Long-running multi-threaded Rust servers (such as ID's HTTP/WebSocket daemon, background indexers, and CRDT sync workers) frequently exhibit creeping RSS memory growth in Linux containers even with zero Rust memory leaks -- caused by allocator arena fragmentation and delayed page return to the OS:

1. Why can default Linux `glibc` `malloc` hold onto hundreds of megabytes of freed memory under Tokio multi-threaded workloads, and how do `jemalloc` and `mimalloc` behave differently?
2. When should hot Rust parsing/rendering paths use a scoped bump arena (`bumpalo`) instead of hammering the global heap, and how does `dhat-rs` expose allocation hotspots?
3. What concrete allocator knobs prevent cgroup OOM kills in memory-constrained containers?

## 2. Primary Source Findings

### 2.1 `glibc` vs. `jemalloc` vs. `mimalloc` (D43)

Rust binaries default to the OS system allocator (`glibc` ptmalloc2 on standard Linux, musl mallocng on static musl), which can be swapped process-wide via `#[global_allocator]` implementing `std::alloc::GlobalAlloc` (see [Rust std::alloc::GlobalAlloc Documentation](https://doc.rust-lang.org/std/alloc/trait.GlobalAlloc.html)).

- **`glibc` ptmalloc2**: Creates up to `8 * num_cores` per-thread arenas on 64-bit Linux; when one Tokio worker allocates a buffer and another worker drops it, cross-thread frees fragment arenas and retain freed pages indefinitely unless `malloc_trim(0)` or `MALLOC_ARENA_MAX` is tuned.
- **`jemalloc`**: Uses deterministic size classes, per-CPU/thread caches, and configurable time-based dirty/muzzy page decay (`dirty_decay_ms`, `muzzy_decay_ms`) to return unused physical pages to the kernel via `madvise(MADV_DONTNEED)`, plus built-in low-overhead heap profiling (see [jemalloc Repository](https://github.com/jemalloc/jemalloc)).
- **`mimalloc`**: Microsoft's compact allocator uses free-list sharding per memory page (rather than per size-class globally), achieving very low allocation latency, tight spatial locality, and fast cross-thread deallocation with minimal external fragmentation (see [mimalloc Repository](https://github.com/microsoft/mimalloc)).

### 2.2 Per-Request Arenas (`bumpalo`) and Heap Profiling (`dhat-rs`) (D44)

Workloads that allocate thousands of short-lived AST nodes, query plan structs, or template strings per request pay repeated allocator-bookkeeping costs. A scoped bump allocator (`bumpalo::Bump`) allocates by incrementing a single pointer and frees the entire request's memory in O(1) when the arena resets or drops (see [bumpalo Crate Documentation](https://docs.rs/bumpalo/latest/bumpalo/)).

To identify where allocations actually occur before tuning allocators, `dhat-rs` instruments `GlobalAlloc` in test/profiling builds to report total bytes allocated, peak live heap (`t-gmax`), short-lived churn, and exact stack traces -- enabling automated heap-budget assertions in CI tests (see [dhat-rs Crate Documentation](https://docs.rs/dhat/latest/dhat/)).

### 2.3 Container OOM Prevention (D45)

Linux cgroup memory limits count resident dirty pages retained by the allocator as active usage, triggering sudden `SIGKILL` (OOM killer) even when live Rust objects occupy half the limit:

- **Aggressive decay in containers**: With `jemalloc`, setting `background_thread:true,dirty_decay_ms:1000,muzzy_decay_ms:1000` (via `MALLOC_CONF`) returns idle pages to the OS quickly after traffic spikes; on `glibc`, bounding `MALLOC_ARENA_MAX=2` or `4` prevents multi-core arena explosion.
- **Explicit cache ceilings**: Cap in-memory blob/document caches using byte-weighted eviction (not just entry counts) so a sudden batch of large documents cannot push RSS past the container limit.

## 3. Design Implications for ID

| Deployment / Path             | Recommended Default for ID                                                           | Trade-Off / Guardrail                                                                            |
| :---------------------------- | :----------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------- |
| Linux server / daemon binary  | Benchmark `mimalloc` or `jemalloc` (with `dirty_decay_ms` tuning) vs. system `glibc` | Verify static musl builds explicitly (musl's default allocator has high multi-thread contention) |
| Query / parser hot paths      | Use `bumpalo` scoped arenas for ephemeral AST/layout trees                           | Avoid storing arena-allocated types with non-trivial `Drop` without `bumpalo::boxed::Box`        |
| Allocation regression testing | Add `dhat-rs` heap-profile tests on core indexing/sync paths                         | Gate on unexpected allocation-count jumps rather than brittle wall-clock times                   |
| Container deployments         | Bound cache sizes by bytes and enable allocator page-return decay                    | Export RSS vs. allocator-active bytes in health metrics to spot fragmentation early              |

## 4. Open Questions and Follow-Up Hooks

- Does switching `pkgs/id` release binaries on Linux (especially `musl` builds) to `mimalloc` or `jemalloc` measurably reduce p99 latency and steady-state container RSS under concurrent sync load?
- Should ID expose an optional feature-gated `jemalloc` heap-profile endpoint (admin-only) for diagnosing production RSS growth without restarting nodes?

## 5. Primary Sources

1. [Rust std::alloc::GlobalAlloc Trait Documentation](https://doc.rust-lang.org/std/alloc/trait.GlobalAlloc.html)
2. [jemalloc Repository](https://github.com/jemalloc/jemalloc)
3. [mimalloc Repository](https://github.com/microsoft/mimalloc)
4. [bumpalo Crate Documentation](https://docs.rs/bumpalo/latest/bumpalo/)
5. [dhat-rs Crate Documentation](https://docs.rs/dhat/latest/dhat/)
   | Deployment / Path | Recommended Default for ID | Trade-Off / Guardrail |
   | :--- | :--- | :--- |
   | Linux server / daemon binary | Benchmark `mimalloc` or `jemalloc` (with `dirty_decay_ms` tuning) vs. system `glibc` | Verify static musl builds explicitly (musl's default allocator has high multi-thread contention) |
   | Query / parser hot paths | Use `bumpalo` scoped arenas for ephemeral AST/layout trees | Avoid storing arena-allocated types with non-trivial `Drop` without `bumpalo::boxed::Box` |
   | Allocation regression testing | Add `dhat-rs` heap-profile tests on core indexing/sync paths | Gate on unexpected allocation-count jumps rather than brittle wall-clock times |
   | Container deployments | Bound cache sizes by bytes and enable allocator page-return decay | Export RSS vs. allocator-active bytes in health metrics to spot fragmentation early |
