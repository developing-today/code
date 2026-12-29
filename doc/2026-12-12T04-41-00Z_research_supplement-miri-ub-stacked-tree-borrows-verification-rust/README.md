# Track I Supplement (I55-I57): Miri Undefined Behavior Detection, Stacked vs. Tree Borrows & Isolation in Rust

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Testing, Verification, Fuzzing & Quality Engineering) -- `I55`, `I56`, `I57`
- **Created**: 2026-12-12T04:41:00Z

## 1. Scope & Motivation

Even a single `unsafe` block -- FFI shims, zero-copy slice casts, custom allocators,
or lock-free atomics -- can introduce Undefined Behavior (UB) that passes ordinary
`cargo test` runs on x86-64 yet miscompiles under LLVM optimization or crashes on
other architectures. **Miri**, Rust's Mid-level Intermediate Representation (MIR)
interpreter, executes Rust test suites dynamically and catches UB, aliasing
violations, and memory leaks directly.

## 2. UB Classes & Aliasing Models Checked by Miri (`I55`)

| Check Category                        | What Miri Detects                                                                                               | Relevant Flag / Note                                              |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| **Memory & Alignment**                | Out-of-bounds accesses, use-after-free, uninitialized reads, unaligned accesses/references                      | Always enabled by default                                         |
| **Invariants & Intrinsics**           | Invalid `bool` / enum discriminants, reaching `unreachable_unchecked`, overlapping `copy_nonoverlapping`        | Always enabled by default                                         |
| **Concurrency & Weak Memory**         | Data races and emulation of weak memory effects (atomic reads returning stale values)                           | Catches missing `Acquire`/`Release` pairs even on x86-64 hosts    |
| **Aliasing (Stacked / Tree Borrows)** | Reference aliasing violations under Stacked Borrows (default) or Tree Borrows (`MIRIFLAGS=-Zmiri-tree-borrows`) | Tree Borrows relaxes certain patterns rejected by Stacked Borrows |
| **Memory Leaks & Endianness**         | Allocations unreachable from global statics at exit; cross-interpretation for big/little-endian targets         | Emulates other target triples without target hardware             |

Primary references:

- `rust-lang/miri` official repository & capabilities overview: https://github.com/rust-lang/miri
- Miri Tree Borrows flag (`MIRIFLAGS=-Zmiri-tree-borrows`) discussion: https://github.com/rust-lang/miri/issues/3657

## 3. Deterministic Isolation & CI Runtime Caveats (`I56`)

- **Default Host Isolation**: By default, Miri replaces host-dependent APIs (system
  RNG entropy, environment variables, wall clocks) with deterministic fake
  implementations so UB reproducers are reproducible. Tests requiring real filesystem
  or OS calls must opt out via `MIRIFLAGS="-Zmiri-disable-isolation"` (note: Miri
  isolation is for determinism, not a security sandbox).
- **Interpreter Overhead**: Miri runs interpreted MIR significantly slower than native
  code, so heavy iteration counts in fuzz/property tests should be scaled down under
  `#[cfg(miri)]` to keep CI runtimes fast.

## 4. Verification Recommendations for ID (`I57`)

1. **Gate Every `unsafe` Crate on `cargo +nightly miri test`**: Run Miri in CI on any
   crate containing `unsafe` blocks, custom binary parsers, or atomic synchronization,
   scaling down loop iterations via `#[cfg(miri)]`.
2. **Cross-Check Endianness on Wire-Format Parsers**: Invoke Miri with a big-endian
   target triple on serialization/deserialization unit tests to catch host-endianness
   assumptions without dedicated hardware.
3. **Test Under Both Stacked and Tree Borrows When Needed**: Keep Stacked Borrows as
   the stricter default; use `MIRIFLAGS=-Zmiri-tree-borrows` only as an explicit
   diagnostic check when evaluating intentional raw-pointer patterns.
   | Check Category | What Miri Detects | Relevant Flag / Note |
   | --- | --- | --- |
   | **Memory & Alignment** | Out-of-bounds accesses, use-after-free, uninitialized reads, unaligned accesses/references | Always enabled by default |
   | **Invariants & Intrinsics** | Invalid `bool` / enum discriminants, reaching `unreachable_unchecked`, overlapping `copy_nonoverlapping` | Always enabled by default |
   | **Concurrency & Weak Memory** | Data races and emulation of weak memory effects (atomic reads returning stale values) | Catches missing `Acquire`/`Release` pairs even on x86-64 hosts |
   | **Memory Leaks & Endianness** | Allocations unreachable from global statics at exit; cross-interpretation for big/little-endian targets | Emulates other target triples without target hardware |
