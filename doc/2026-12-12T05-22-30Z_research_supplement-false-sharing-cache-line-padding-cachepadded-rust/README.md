# Track D Supplement (D61-D63): False Sharing, Cache-Line Alignment & crossbeam_utils::CachePadded in Rust

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Performance, Concurrency & Systems Runtime) -- `D61`, `D62`, `D63`
- **Created**: 2026-12-12T05:22:30Z

## 1. Scope & Motivation

When two threads on different CPU cores independently update two adjacent atomic
variables (such as a ring buffer's `head` and `tail` indices, or per-worker counters)
that happen to occupy the same CPU cache line, every write invalidates the entire
cache line for the other core. This **false sharing** stalls multi-core scaling even
when no logical data is shared between threads.

## 2. `crossbeam_utils::CachePadded<T>` Architecture Rules (`D61`)

| Target Architecture                             | Assumed Cache-Line Alignment `N` | Layout Guarantee                                                                              |
| ----------------------------------------------- | -------------------------------- | --------------------------------------------------------------------------------------------- |
| **`x86_64`, `aarch64`, `powerpc64`**            | **128 bytes**                    | Accounts for spatial adjacent-line prefetchers (Intel) and 128B lines (Apple Silicon / ARM64) |
| **`s390x`**                                     | **256 bytes**                    | Matches mainframe cache-line width                                                            |
| **`arm`, `mips`, `mips64`, `sparc`, `hexagon`** | **32 bytes**                     | Avoids excessive memory overhead on smaller targets                                           |
| **`m68k`**                                      | **16 bytes**                     | Compact embedded alignment                                                                    |
| **All other targets**                           | **64 bytes**                     | Conservative general default                                                                  |

Key guarantees from `crossbeam-utils`:

- Size of `CachePadded<T>` is the smallest multiple of `N` bytes large enough to hold
  `T`; alignment is `max(N, align_of::<T>())`.
- Since `crossbeam-utils 0.8.22`, `CachePadded<T>` is `#[repr(C)]`, guaranteeing that
  the pointer to `CachePadded<T>` has the same address as the pointer to the inner `T`.

Primary references:

- `crossbeam_utils::CachePadded` documentation: https://docs.rs/crossbeam-utils/*/crossbeam_utils/struct.CachePadded.html
- `crossbeam_utils` crate overview (`CachePadded`, `Backoff`): https://docs.rs/crossbeam-utils
- `crossbeam_utils` `cache_padded.rs` source: https://docs.rs/crossbeam-utils/latest/src/crossbeam_utils/cache_padded.rs.html

## 3. When to Pad vs. When Not to Pad (`D62`)

- **Do Pad**: Producer `head` and consumer `tail` indices in bounded queues
  (`struct Queue<T> { head: CachePadded<AtomicUsize>, tail: CachePadded<AtomicUsize>, ... }`),
  sharded per-core metrics counters, and frequently mutated lock headers.
- **Do Not Pad Blindly**: Wrapping thousands of small heap objects or read-mostly
  records in `CachePadded<T>` bloats working-set memory by 128+ bytes per element and
  hurts L1/L2 cache density. Always verify contention with multi-threaded benchmarks
  before adding padding.

## 4. Performance Guidelines for ID (`D63`)

1. **Use `CachePadded<T>` Instead of Hardcoding `#[repr(align(64))]`**: Hardcoding
   64 bytes still suffers false sharing on 128-byte Apple Silicon (`aarch64`) cache
   lines and x86-64 adjacent-line prefetchers; `CachePadded<T>` tracks per-architecture
   sizing automatically.
2. **Separate Read-Mostly Config from Hot Atomics**: Group immutable or read-mostly
   fields away from hot `AtomicUsize`/`AtomicU64` counters inside shared runtime
   structs so writer invalidations never evict read-only metadata.
3. **Pair with `crossbeam_utils::Backoff` in Spin Loops**: When a brief user-space
   spin loop is unavoidable, use `Backoff` rather than a tight atomic spin to reduce
   cache-coherency bus traffic.
   | Target Architecture | Assumed Cache-Line Alignment `N` | Layout Guarantee |
   | --- | --- | --- |
   | **`x86_64`, `aarch64`, `powerpc64`** | **128 bytes** | Accounts for spatial adjacent-line prefetchers (Intel) and 128B lines (Apple Silicon / ARM64) |
   | **`s390x`** | **256 bytes** | Matches mainframe cache-line width |
   | **`arm`, `mips`, `mips64`, `sparc`, `hexagon`** | **32 bytes** | Avoids excessive memory overhead on smaller targets |
   | **`m68k`** | **16 bytes** | Compact embedded alignment |
   | **All other targets** | **64 bytes** | Conservative general default |
