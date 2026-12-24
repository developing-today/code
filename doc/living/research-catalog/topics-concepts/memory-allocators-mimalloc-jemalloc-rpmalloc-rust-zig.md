# Memory Allocators: `mimalloc`, `jemalloc`, `rpmalloc` & Zig Allocator Patterns

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b016-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

Default `glibc` `ptmalloc2` and `musl` `mallocng` allocators often suffer severe lock contention or RSS fragmentation under multi-threaded Rust workloads. Evaluating drop-in global allocators (**`mimalloc`**, **`tikv-jemallocator`**, **`rpmalloc`**) alongside Zig's explicit `Allocator` interface (`ArenaAllocator`, `FixedBufferAllocator`, `DebugAllocator`)—and verifying 16 KB page-size behavior on Android ARM64—unlocks predictable tail latency and lower memory footprints.

## Research Questions for `r2` Promotion

1. **Multi-Threaded Tail Latency & RSS**: Benchmark `glibc` vs. `musl` vs. `mimalloc` vs. `jemalloc` under Rayon/Tokio/Monoio workloads.
2. **16 KB Page-Size Reclamation**: Verify `madvise(MADV_DONTNEED)` / `MADV_FREE` behavior across `mimalloc` and `jemalloc` on 16 KB ARM64 kernels.
3. **Arena & Frame Allocators**: Map Zig/Rust arena patterns for compiler passes and 60 Hz game frames.

## Related Catalog Entries

- [Linux `io_uring` & Rust Completion Runtimes](../topics-concepts/linux-io-uring-rust-runtimes-seccomp.md)
- [Rust & Zig `cdylib` FFI, `C-unwind` & UniFFI ABI Boundaries](../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md)
- [Latency Ladder](../crosscutting/latency-ladder.md)

## Initial Sources

- [The Rust Performance Book — Profiling & DHAT](https://nnethercote.github.io/perf-book/profiling.html)
