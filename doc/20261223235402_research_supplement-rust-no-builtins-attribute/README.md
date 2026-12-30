# Research Supplement: Rust Reference -- The `no_builtins` Crate-Level Attribute

- **Track / Cells**: Track D (`D802-D804`)
- **Batch**: `21513-b606` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Reference, _Code generation attributes_ (`[attributes.codegen.no_builtins]`): https://doc.rust-lang.org/reference/attributes/codegen.html

## 1. Purpose and Semantics

The `no_builtins` attribute (`#![no_builtins]`) is a crate-level code generation attribute that disables compiler optimizations that recognize certain code patterns (such as byte-copying or zeroing loops) and replace them with calls to library functions that are assumed to exist in the target runtime -- commonly C runtime routines such as `memcpy` or `memset`.

## 2. Syntax, Scope, and Primary Use Case

- **Position**: Crate level only (inner attribute `#![no_builtins]` at the crate root).
- **Primary use case**: Implementing low-level runtime or builtin libraries (most notably `compiler_builtins`, freestanding kernels, or custom C-library shims) where the crate itself defines `memcpy`, `memset`, `memmove`, or `memcmp`. Without `#![no_builtins]`, the backend optimizer (LLVM) can recognize the loop body inside `memcpy` and lower it into a recursive call to `memcpy`, causing infinite recursion and stack overflow.

## 3. Caveats and Toolchain Interactions

1. **Not an absolute guarantee of zero builtin calls**: Applying `#![no_builtins]` disables loop-idiom / pattern-recognition rewriting in the attributed crate, but it does **not** guarantee that the final linked binary is completely free of calls to `memcpy`/`memset` or similar routines. For example, code in `core` or `std` (or backend lowering for large struct copies/intrinsics) may still emit calls to those symbols.
2. **LTO interaction**: Marking a crate with `#![no_builtins]` restricts how it participates in Link-Time Optimization (LTO) so that cross-crate inlining/optimization passes do not re-introduce builtin synthesis into functions that must remain builtin-free.
3. **Spec-gen audit guidance**: Reserve `#![no_builtins]` for crates that actually define runtime memory/math builtins or operate in freestanding startup code prior to builtin availability; general application crates should avoid it because disabling builtin lowering can measurably regress memory-copy and initialization performance.
