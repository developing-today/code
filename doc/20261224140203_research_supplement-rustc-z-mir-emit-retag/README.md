# Research Supplement: `rustc -Z mir-emit-retag` Compiler Flag

- **Track / Cells**: Track I (`I838-I840`)
- **Batch**: `21513-b635` (`code-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://github.com/rust-lang/rust/issues/142646

## Overview

`-Z mir-emit-retag` is an unstable nightly `rustc` compiler flag (default: `no`) that instructs MIR construction to emit `Retag` statements into the Mid-level Intermediate Representation (MIR). These `Retag` MIR statements are consumed by interpreters such as `miri` to enforce Rust's pointer aliasing and provenance models (Stacked Borrows / Tree Borrows) at reference creation, function entry, and raw pointer conversion boundaries.

## Compiler Behavior and Flag Interactions

- **Syntax**: `-Z mir-emit-retag=val` (boolean/mode value; defaults to disabled during ordinary compilation so normal builds incur zero MIR retagging overhead).
- **Implies `-Z mir-opt-level=0`**: Enabling `-Z mir-emit-retag` automatically disables MIR optimization passes (`-Z mir-opt-level=0`), ensuring that MIR transformations do not reorder, elide, or invalidate `Retag` statements before interpretation by `miri`.
- **Interpreter-Only Semantics**: `Retag` statements are ignored by LLVM/Cranelift code generation backends and exist specifically for MIR-level semantic interpreters and MIR inspection (`--emit=mir`).

## Practical Usage

- `cargo miri` enables `-Z mir-emit-retag` under the hood so Miri can observe every reference reborrow and detect aliasing Undefined Behavior during test execution.
- Compiler and unsafe-code developers also pass `-Z mir-emit-retag` alongside `--emit=mir` when auditing where `rustc` inserts retagging operations in desugared functions or `async`/`await` state machines.
