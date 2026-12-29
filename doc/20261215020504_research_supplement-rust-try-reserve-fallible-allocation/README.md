# Research Supplement: Rust `try_reserve` -- Fallible Collection Allocation & Overcommit Caveats

- **Batch**: `21513-b185` (`code-producer-seat`)
- **Track / Cells**: Track D (`D244`-`D246`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Rust Tracking Issue #48043: `try_reserve` (RFC 2116 fallible collection allocation)](https://github.com/rust-lang/rust/issues/48043) and the [`try_reserve` crate documentation](https://crates.io/crates/try_reserve), covering fallible pre-allocation in `std::collections` / `Vec`, error taxonomy, and OS overcommit limits.

## 2. `TryReserveError` & `TryReserveErrorKind` Taxonomy (`D244`)

- **Fallible reservation vs aborting `reserve`**: Standard `reserve(additional)` invokes the global OOM handler (aborting the process) on allocation failure. `try_reserve(additional)` and `try_reserve_exact(additional)` return `Result<(), TryReserveError>`, letting parsers, servers, and codecs reject oversized requests gracefully.
- **Two failure modes (`TryReserveErrorKind`)**:
  - `CapacityOverflow`: The computed allocation size exceeds the collection's maximum representable capacity (typically `isize::MAX` bytes) before ever calling the allocator.
  - `AllocError { layout }`: The underlying memory allocator rejected the allocation request for the specified `Layout`.
- **Stability boundary (`#48043`)**: While `try_reserve` methods and the opaque `TryReserveError` type are stable on `Vec`, `String`, `HashMap`, and `VecDeque`, inspecting or constructing the inner `TryReserveErrorKind` enum directly remains tracked under `#48043`.

## 3. The OS Memory Overcommit Caveat (`D245`)

- **Virtual reservation != physical backing**: On operating systems with optimistic memory overcommit (such as default Linux configurations), `try_reserve(n)` can return `Ok(())` even when `n` approaches or exceeds available physical RAM, because the kernel defers physical page assignment until first-touch page faults.
- **Late OOM-killer risk**: Writing into the reserved buffer can still trigger the OS OOM killer after `try_reserve` succeeded, unless overcommit is disabled, the process runs inside a cgroup/container memory limit, or the application wraps a capped global allocator enforcing a budget strictly below physical RAM.

## 4. Defense-in-Depth for Untrusted Inputs (`D246`)

- **Cap before reserving**: Never pass an untrusted length prefix directly into `try_reserve(wire_len)` without an explicit upper bound; even if `try_reserve` fails cleanly on `usize::MAX`, moderate attacker-chosen sizes (hundreds of MiB) can still cause memory spikes under overcommit.

## 5. Actionable Engineering Takeaways

1. **Use `try_reserve` on all collection growths driven by network or file length prefixes**: Turns `CapacityOverflow` and allocator exhaustion into recoverable `Err` paths instead of process aborts.
2. **Pair `try_reserve` with explicit per-message byte caps or incremental growth**: Protects against Linux overcommit returning `Ok(())` for allocations that later fault and trigger the OOM killer.
3. **Run services inside cgroups or with a capped allocator when deterministic OOM errors are required**: Ensures allocator limits fire synchronously inside `try_reserve` rather than asynchronously on page fault.

## 6. References

- [GitHub `rust-lang/rust#48043`: Tracking issue for `try_reserve` (RFC 2116 fallible collection allocation)](https://github.com/rust-lang/rust/issues/48043)
- [crates.io `try_reserve`: `TryReserveError` and `TryReserveErrorKind` Reference](https://crates.io/crates/try_reserve)
