# Zig 0.16 `std.Io` — Colorless Async & Pluggable `Io.Threaded` / `Io.Evented` Interface

- **Slug**: `zig-std-io-colorless-async-interface`
- **Category**: `protocols-standards`
- **Lane**: `lane-3 (languages-apps-runtimes)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [Zig 0.16.0 Colorless `std.Io` & Self-Hosted Linker](../software-tools/zig-016-colorless-std-io-self-hosted-linker.md)
  - [Testing Doctrine: PBT & MBT](../crosscutting/testing-doctrine-pbt-mbt.md)

## Overview

Introduced in **Zig 0.16.0 (April 2026)**, **`std.Io`** reimagines asynchronous I/O as a **runtime-swappable interface passed as an explicit function parameter**—analogous to `std.mem.Allocator`. Calling `io.async()` returns a `Future` that can be awaited or canceled without coloring the enclosing function signature, enabling the exact same Zig library code to execute over `Io.Threaded` (blocking/thread-pool/single-threaded eager) or `Io.Evented` (`io_uring`, `kqueue`, macOS Grand Central Dispatch userspace fibers).

## Open Questions for Deep Research (`r2`)

1. Benchmark `Io.Evented` (`Io.Uring`) userspace stack-switching latency and fiber memory overhead vs. Rust `tokio` and `compio` (`io_uring`).
2. Evaluate writing a deterministic fault-injecting `std.Io` implementation for simulation testing in Roc/Zig platform hosts.

## Primary Links

- [Zig in 2026: Colorless Async I/O and the Road to 1.0 (bokvi blog, Jul 2026)](https://blog.bokvi.com/blog/zig-in-2026/)
- [Zig 0.16 Features & `Io.Evented` Overview (daily.dev, Apr 2026)](https://daily.dev/blog/zig-0-16-new-features-release-date-developers-need-to-know/)
