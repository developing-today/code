# Research Supplement: `rustc` Polymorphization (`-Z polymorphize`)

- **Batch**: `21513-b400` (Track I, cells `I529-I531`)
- **Primary Sources**:
  - Rust Project Goal -- Polymorphic code generation experiment: <https://github.com/rust-lang/goals/issues/758>
  - Rust Internals -- Add back polymorphization (referencing redesign issue `rust-lang/rust#124962`): <https://internals.rust-lang.org/t/add-back-polymorphization/22879>

## 1. Unused Generic Parameter Analysis and Monomorphization Reduction

Because LLVM IR has no native representation of Rust generics, `rustc` normally monomorphizes generic functions, closures, and generators once per concrete substitution, increasing compile time, LLVM IR volume, and binary size. Polymorphization (`-Z polymorphize`, originally implemented in `compiler/rustc_monomorphize/src/polymorphize.rs`) detects generic parameters that are unused in the body of an item so multiple equivalent monomorphic instances can be merged into a single polymorphic instance without introducing dynamic dispatch or runtime overhead.

## 2. Design Constraints and Ongoing Redesign

- **Semantics vs. Dynamic Dispatch**: Unused-generic polymorphization preserves static dispatch performance (analogous to deduplicating identical monomorphic instances at the compiler/linker level), distinct from automatically replacing `impl Trait` with `dyn Trait`.
- **Correctness Edge Cases**: Active polymorphic codegen work (`rust-lang/goals#758`, proof-of-concept `rust-lang/rust#160300`, and redesign tracking in `rust-lang/rust#124962`) demonstrates compiling `std` with fewer generated instances while resolving strict soundness constraints around generic parameters with custom `Drop` implementations and reflection via `TypeId`.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust project URLs resolve.
