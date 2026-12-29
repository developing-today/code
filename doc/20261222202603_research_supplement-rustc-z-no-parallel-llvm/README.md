# `rustc` Unstable Flag: `-Z no-parallel-llvm`

- **Batch**: `21513-b551` (`code-producer-seat`, Track I: `I730-I732`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Sources

This supplement summarizes the behavior and diagnostic use cases of the unstable `rustc` flag `-Z no-parallel-llvm`, grounded in:

1. Guide to Rustc Development (_Debugging LLVM_): `http://salewski.email/rustc-guide/backend/debugging.html`.
2. `rust-lang/rust` Issue #92109 (inspecting LLVM pass pipelines with `-Z no-parallel-llvm`): `https://github.com/rust-lang/rust/issues/92109`.
3. `rust-lang/rust` Issue #54878 (deterministic reproducer builds using `-Z no-parallel-llvm`): `https://github.com/rust-lang/rust/issues/54878`.

## Behavior and Purpose

- By default, `rustc` compiles distinct codegen units (CGUs) through the LLVM backend in parallel across worker threads.
- Passing `-Z no-parallel-llvm` disables parallel LLVM compilation of distinct compilation units, executing LLVM optimization and code generation sequentially on a single thread.

## Primary Diagnostic Use Cases

1. **Readable LLVM pass dumps**: When combined with `-Z print-llvm-passes` (or `-C llvm-args=-debug-pass=Structure`) and `-C codegen-units=1`, `-Z no-parallel-llvm` prevents interleaved stderr output from multiple concurrent LLVM threads, producing deterministic, readable pass-pipeline logs.
2. **Isolating backend race conditions and reproducers**: Disabling parallel LLVM execution helps compiler developers determine whether an LLVM crash, assertion failure, or codegen bug is sensitive to multithreaded execution or persists in a single-threaded reproducer.
3. **Profiling trade-off**: Because `-Z no-parallel-llvm` serializes backend work, it increases wall-clock compile time on multi-core hosts and is intended strictly for debugging and compiler diagnostics rather than production release builds.
