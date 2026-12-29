# Track D Supplement (D52-D54): Memory Allocators, Arena Allocation & jemalloc/mimalloc Tuning in Rust

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Performance, Systems & Runtime Engineering) -- `D52`, `D53`, `D54`
- **Created**: 2026-12-12T01:41:00Z

## 1. Scope & Motivation

Long-running Rust servers that parse documents, build inverted search indexes, and
handle concurrent WebSocket/HTTP connections perform millions of small, short-lived
allocations across worker threads. Under the default system allocator (such as glibc
`ptmalloc2` or musl's allocator), multi-threaded churn can cause lock contention and
sticky RSS fragmentation that never returns to the OS cleanly. This supplement compares
drop-in global allocators (`mimalloc`, `tikv-jemallocator`) and local bump arenas
(`bumpalo`) for ID.

## 2. Global Allocators & Local Arenas (`D52`)

| Strategy       | Crate               | Mechanism                                                               | Best Fit                                                                    | Trade-offs                                                                    |
| -------------- | ------------------- | ----------------------------------------------------------------------- | --------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| **Bump Arena** | `bumpalo`           | Monotonic pointer bump inside contiguous chunks; en-masse reset         | Phase-scoped parsing, AST construction, Markdown rendering, request scratch | No individual free; `Drop` not run unless wrapped in `bumpalo::boxed::Box<T>` |
| **`mimalloc`** | `mimalloc`          | Thread-local sharded free lists; optional `secure` mode (~10% overhead) | Cross-platform CLI & server binaries (Linux/macOS/Windows/musl)             | Slight binary size addition; C library build via `cc`                         |
| **`jemalloc`** | `tikv-jemallocator` | Size-classed arenas, thread caches, rich heap profiling                 | Linux long-running daemons needing heap profiling and bounded fragmentation | Not supported on MSVC Windows; heavier build footprint than `mimalloc`        |

Primary references:

- `bumpalo` crate documentation: https://docs.rs/bumpalo
- `mimalloc` Rust crate documentation: https://docs.rs/mimalloc
- `tikv-jemallocator` crate documentation: https://docs.rs/tikv-jemallocator/

## 3. Arena Lifecycle & Drop Safety (`D53`)

Bump allocation eliminates per-object metadata and free-list traversal: allocating an
object is a single bounds check and pointer addition, and resetting the arena reclaims
all memory in O(1). However, `bumpalo::Bump::reset()` does **not** invoke `Drop` on
plain `&mut T` values allocated in the arena:

- Store plain-old-data (`Copy`) structs, string slices (`bump.alloc_str`), and arena
  collections (`bumpalo::collections::Vec`, `String`) inside the arena so no external
  resources leak on reset.
- When a value owns an external handle or heap buffer outside the arena, wrap it in
  `bumpalo::boxed::Box<T>` so `Drop` executes deterministically when the wrapper exits
  scope.
- Reuse a per-worker `Bump` arena with `.reset()` across requests only if you cap its
  maximum retained capacity (e.g., drop and recreate if `allocated_bytes()` exceeds a
  high-water threshold) so one huge document does not pin RSS forever.

## 4. Actionable Recommendations for ID (`D54`)

1. **Benchmark Before Switching Global Allocator**: Measure p99 latency and steady-state
   RSS under realistic multi-client sync load before adding `#[global_allocator]` to
   the `id` binary; prefer `mimalloc` if cross-platform parity (including musl static
   builds and Windows) is needed, or `tikv-jemallocator` on Linux server targets when
   heap profiling is desired.
2. **Use `bumpalo` for Phase-Scoped Hot Paths**: Apply local bump arenas to Markdown/AST
   rendering and diff/index passes where hundreds of temporary nodes share a single
   request lifetime.
3. **Avoid Global Allocator in Library Crates**: Only set `#[global_allocator]` in
   top-level binary crates (`bin`), never in reusable library crates, so downstream
   consumers and test harnesses remain composable.
   | Strategy | Crate | Mechanism | Best Fit | Trade-offs |
   | --- | --- | --- | --- | --- |
   | **Bump Arena** | `bumpalo` | Monotonic pointer bump inside contiguous chunks; en-masse reset | Phase-scoped parsing, AST construction, Markdown rendering, request scratch | No individual free; `Drop` not run unless wrapped in `bumpalo::boxed::Box<T>` |
   | **`mimalloc`** | `mimalloc` | Thread-local sharded free lists; optional `secure` mode (~10% overhead) | Cross-platform CLI & server binaries (Linux/macOS/Windows/musl) | Slight binary size addition; C library build via `cc` |
   | **`jemalloc`** | `tikv-jemallocator` | Size-classed arenas, thread caches, rich heap profiling | Linux long-running daemons needing heap profiling and bounded fragmentation | Not supported on MSVC Windows; heavier build footprint than `mimalloc` |
