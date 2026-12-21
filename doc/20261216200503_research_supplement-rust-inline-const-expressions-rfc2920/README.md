# Rust Inline `const { ... }` Expressions (RFC 2920 / Rust 1.79.0)

- **Track / Cells**: Track D (`D352`-`D354`)
- **Batch**: `21513-b266`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

Stabilized in **Rust 1.79.0** (June 13, 2024; specified in **RFC 2920**), inline `const { ... }` expressions allow anonymous constant blocks to appear directly in expression position. Unlike ordinary runtime expressions that depend on backend optimization passes for constant folding, an inline `const` block is **guaranteed** to be evaluated at compile time by the Rust const evaluator (Miri/CTFE).

## Key Capabilities Compared to Standalone `const` Items

Prior to Rust 1.79.0, forcing compile-time evaluation required declaring a named `const NAME: Type = ...;` item. Inline `const` blocks eliminate three major ergonomic and expressive limitations of standalone `const` items:

1. **Access to Enclosing Generic Parameters**: Standalone `const` items inside generic functions cannot reference the enclosing function's type parameters (`T`) or const parameters (`const N: usize`). Inline `const { ... }` blocks **can** reference outer generic type and const parameters directly.
2. **Type Inference**: Inline `const` blocks participate in surrounding type inference and do not require an explicit type annotation, unlike `const X: T = ...;`.
3. **Zero Boilerplate Naming**: One-off compile-time computations can be written inline at the point of use without introducing helper constants or associated-const wrapper traits.

## Idiomatic Patterns Unlocked by Inline `const`

### 1. Non-`Copy` Array Repeat Initializers

Rust's array repeat syntax `[expr; N]` requires `expr` to either implement `Copy` or be a constant expression. For generic `Option<T>` where `T` is not `Copy`, `[None; N]` fails to compile unless `None` is lifted into a constant:

```rust
fn empty_slots<T, const N: usize>() -> [Option<T>; N] {
    [const { None }; N]
}
```

Because `const { None }` is evaluated as a constant value for each monomorphized `T`, the compiler initializes all `N` array elements without requiring `T: Copy`.

### 2. Generic Compile-Time Assertions (Post-Monomorphization Errors)

Because inline `const` blocks can inspect generic type and const parameters (such as `core::mem::size_of::<T>()` or `N`), libraries can enforce invariants at compile time:

```rust
fn check_alignment<T>() {
    const {
        assert!(core::mem::align_of::<T>() >= 4);
    }
}
```

When a caller instantiates `check_alignment::<u8>()`, the assertion triggers a **post-monomorphization error** during compilation rather than panicking at runtime.

### 3. Guaranteed Compile-Time Precomputation

Wrapping a pure `const fn` call in `const { compute_table() }` guarantees that the work happens at compile time even in unoptimized debug builds, and produces a compile error if the expression accidentally becomes non-const during refactoring.

## Caveats and Constraints

- **No Runtime Variable Captures**: An inline `const` block cannot capture local runtime variables (`let x = ...;`), because its value must be computable solely from compile-time constants and generic parameters.
- **Post-Monomorphization Error Timing**: Compile-time assertions inside generic inline `const` blocks are checked only when the enclosing function is actually instantiated (monomorphized) for concrete type/const arguments. Library authors should keep this in mind when designing public APIs, as `cargo check` without instantiation will not fire the assertion, whereas trait-bound checks fail earlier at call sites.
- **Evaluation Side Effects**: Panics inside `const { ... }` are always hard compile errors when the block is evaluated, and dead-code branches that are still monomorphized may trigger evaluation depending on reachability rules.

## Primary Sources

- [Announcing Rust 1.79.0 (Official Rust Blog)](https://blog.rust-lang.org/2024/06/13/Rust-1.79.0/)
- [Rust Internals Discussion: Quick thought -- const blocks](https://internals.rust-lang.org/t/quick-thought-const-blocks/7803)
